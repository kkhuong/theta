//! The bunching effect in the enumerated engine's showdowns ([`crate::bunching`]): who folded on the way to each
//! showdown, and the two-way ones' tables, kept up to the strategies (three-way: [`super::three_way`]). What the folders do to the decisions: [`super::tilt`].

use super::*;

impl EndBunch {
    /// A change of one player's reach in the plain weights (`other`: the other player's reach).
    pub(super) fn add_plain(&mut self, local: usize, delta: &[f64], other: &[f64]) {
        let weight = &mut self.weight[1 - local];
        for h in (0..N).filter(|&h| delta[h] != 0.0) {
            for (o, r) in self.plain[h * N * 3..(h + 1) * N * 3]
                .as_chunks::<3>()
                .0
                .iter()
                .enumerate()
            {
                let v = delta[h] * (r[0] + r[1] + r[2]);
                weight[o] += v;
                self.total += v * other[o];
            }
        }
    }
}

/// A bunched showdown counts hands by the plain tables (all three ranges after a third player folded) and values them by the
/// folders' table. Where the live hands block nearly all of what a folder folds, that table can have nothing for hands that still
/// count: their value is then the plain table's, for one class ([`End::fill_blocked`]) and for all together ([`End::blocked_outcomes`]).
/// Without it a value would be 0 / 0, and the best responses above it not a number.
impl End {
    /// How often each outcome (tie, win, loss of the player at `local`) comes for their class `h` by the plain table.
    fn plain_row(&self, b: &EndBunch, local: usize, h: usize) -> [f64; 3] {
        let mut row = [0.0; 3];
        for (o, reach) in self.reach[1 - local].iter().enumerate().filter(|(_, &reach)| reach > 0.0) {
            for k in 0..3 {
                row[k] += reach * b.plain[(h * N + o) * 3 + k];
            }
        }
        row
    }

    /// The outcomes of a bunched two-way showdown over all hands by the plain table, as [`End::outcome_total`] has them by the folders', and
    /// their sum, where the folders' table has none. `None`: it has, or it is no bunched showdown, or nobody gets here.
    pub(super) fn blocked_outcomes(&self) -> Option<([f64; 3], f64)> {
        let b = self.bunch.as_ref().filter(|_| self.total <= EPS)?;
        let mut outcomes = [0.0; 3];
        for (h, reach) in self.reach[0].iter().enumerate().filter(|(_, &reach)| reach > 0.0) {
            for (sum, row) in outcomes.iter_mut().zip(self.plain_row(b, 0, h)) {
                *sum += reach * row;
            }
        }
        let total: f64 = outcomes.iter().sum();
        (total > EPS).then_some((outcomes, total))
    }

    /// The plain table's value for each class that counts and has none.
    pub(super) fn fill_blocked(&self, local: usize, equity: &[f64], evs: &mut HandEvs) {
        let Some(b) = &self.bunch else { return };
        for h in 0..N {
            if evs.weight[h] <= EPS || !evs.ev[h].is_nan() {
                continue;
            }
            let row = self.plain_row(b, local, h);
            let weight: f64 = row.iter().sum();
            if weight > 0.0 {
                // `equity` is by the first player's outcomes.
                let equity = if local == 0 { [equity[0], equity[1], equity[2]] } else { [equity[0], equity[2], equity[1]] };
                evs.ev[h] = row.iter().zip(equity).map(|(w, e)| w * e).sum::<f64>() / weight;
            }
        }
    }
}

/// `run` of every job, on [`crate::resources::threads`] threads; each job on one, so the results do not depend on how many.
pub(super) fn on_threads<J: Sync, T: Send>(jobs: &[J], run: impl Fn(&J) -> T + Sync) -> Result<Vec<T>, theta_runtime::error::Error> {
    let threads = crate::resources::threads_for(crate::tuning::Workload::Nash).min(jobs.len());
    let stop = crate::interrupt::flag();
    let stopped = || stop.as_ref().is_some_and(|f| f.load(Ordering::Relaxed));
    if threads <= 1 {
        return jobs.iter().map(|job| { crate::interrupt::check()?; Ok(run(job)) }).collect();
    }
    let next = AtomicUsize::new(0);
    let slots: Vec<Mutex<Option<T>>> = jobs.iter().map(|_| Mutex::new(None)).collect();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                crate::resources::as_worker(|| while !stopped() {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(job) = jobs.get(i) else { break };
                    *slots[i].lock().unwrap() = Some(run(job));
                })
            });
        }
    });
    slots
        .into_iter()
        .map(|s| s.into_inner().unwrap().ok_or_else(|| crate::interrupt::STOPPED.into()))
        .collect()
}

/// The matchup table of each list of folded ranges.
fn built_tables<F: std::borrow::Borrow<Vec<Hands>> + Sync>(jobs: &[F], compat: Compat) -> Result<Vec<Arc<Vec<f64>>>, String> {
    let board = bunch::BoardTable::get()?;
    let results = two_way(compat);
    Ok(on_threads(jobs, |folds| {
        let models: Vec<bunch::FolderModel> = folds.borrow().iter().map(|f| bunch::FolderModel::new(f)).collect();
        Arc::new(bunch::two_way(results, &models, board))
    })?)
}

impl Solver {
    /// The bookkeeping check for a player's classes at any node.
    pub(super) fn reading_check(&self) -> Outweigh {
        match self.bunching {
            Bunching::None => Outweigh::Strict,
            Bunching::Folded => Outweigh::Known,
        }
    }

    /// Whether the solve models the bunching effect.
    pub fn bunching(&self) -> Bunching {
        self.bunching
    }

    /// Turns the bunching effect on or off ([`crate::bunching`]). On: every two-way showdown that
    /// players folded on the way to weights its matchups by the folders' fold ranges, which follow the
    /// strategies being solved (refreshed when a folder's range moves by more than 0.002 in some class;
    /// nodelocked folders keep theirs).
    /// Two-way showdowns after a third player put chips in and folded count that player as a folder too
    /// (their range: the raise or call frequency times the fold frequency). Three-way showdowns: the plain table and
    /// what the folders shift, measured ([`three_way`]).
    pub fn set_bunching(&mut self, bunching: Bunching) -> Result<(), String> {
        if bunching == Bunching::Folded {
            bunch::BoardTable::get()?;
        }
        self.bunching = bunching;
        self.set_folders()?;
        self.refresh_bunching()?;
        // The GPU was chosen before the bunching effect came on: `gpu_only` is an error, else the CPU with the reason.
        let refused = self.gpu_refusal();
        if let (Some(g), Some(why)) = (self.gpu.as_mut().filter(|g| g.on), refused) {
            g.on = false;
            g.failure = Some(why.clone());
            if g.strict {
                return Err(theta_runtime::fault::said::gpu().text(format!("{}gpu: {why}", theta_runtime::device::DEVICE_REFUSED)));
            }
        }
        Ok(())
    }

    /// Who folded on the way to each showdown, their tables still to be made ([`Self::refresh_bunching`]).
    pub(super) fn set_folders(&mut self) -> Result<(), String> {
        let (bunching, compat) = (self.bunching, self.setup.compat);
        let folders: Vec<Option<Folders>> = (0..self.nodes.len())
            .map(|i| {
                if bunching == Bunching::Folded {
                    self.folders_of(i)
                } else {
                    None
                }
            })
            .collect();
        for (index, folders) in folders.into_iter().enumerate() {
            let end = match &mut self.nodes[index].kind {
                NodeKind::End(end) => end,
                NodeKind::Decision(d) => {
                    d.tilt = None;
                    continue;
                }
            };
            let had = end.bunch.take().is_some();
            end.shift = None;
            match folders {
                Some(folders) if !folders.is_empty() && end.kind == EndKind::Showdown3 => {
                    end.shift = Some(Box::new(three_way::EndShift::new(folders)));
                }
                Some(folders) if !folders.is_empty() => {
                    let mut b = EndBunch {
                        folders,
                        folds: Vec::new(),
                        table: Arc::new(Vec::new()),
                        plain: two_way(compat),
                        weight: [vec![0.0; N], vec![0.0; N]],
                        total: 0.0,
                    };
                    if end.triple.is_none() {
                        b.add_plain(1, &end.reach[1], &[0.0; N]);
                        b.add_plain(0, &end.reach[0], &end.reach[1]);
                    }
                    end.bunch = Some(Box::new(b));
                }
                _ if had => end.rebuild_two_way(compat)?,
                _ => {}
            }
        }
        Ok(())
    }

    /// The showdowns' tables of the ranges they have (a file's), without touching what was counted with them.
    pub(super) fn tables_of_the_folded(&mut self) -> Result<(), String> {
        let mut of: HashMap<Folders, usize> = HashMap::new();
        let mut jobs: Vec<Vec<Hands>> = Vec::new();
        let mut ends = Vec::new();
        for (index, node) in self.nodes.iter().enumerate() {
            let NodeKind::End(End { bunch: Some(b), .. }) = &node.kind else { continue };
            if b.folds.is_empty() {
                continue;
            }
            let j = *of.entry(b.folders.clone()).or_insert_with(|| {
                jobs.push(b.folds.clone());
                jobs.len() - 1
            });
            ensure!(jobs[j] == b.folds, "two showdowns after the same folds have other ranges for them");
            ends.push((index, j));
        }
        if jobs.is_empty() {
            return Ok(());
        }
        let built = built_tables(&jobs, self.setup.compat)?;
        for (index, j) in ends {
            if let NodeKind::End(End { bunch: Some(b), .. }) = &mut self.nodes[index].kind {
                b.table = Arc::clone(&built[j]);
            }
        }
        Ok(())
    }

    /// Whether an action of a decision is its actor's fold.
    pub(super) fn folds_at(&self, index: usize, position: usize) -> bool {
        self.nodes[index].decision().is_some_and(|d| {
            let edge = self.nodes[d.children[position]].edge.first();
            edge.is_some_and(|a| a.kind == ActionKind::Fold && a.player as usize == d.actor)
        })
    }

    /// The folders on the way to a showdown that the bunching effect applies to ([`Folders`]): every
    /// player not in the showdown who folded on the way, with all their actions on the way (a third player who
    /// put chips in and then folded included). `None` for other nodes.
    fn folders_of(&self, index: usize) -> Option<Folders> {
        let node = &self.nodes[index];
        let NodeKind::End(end) = &node.kind else {
            return None;
        };
        if !matches!(end.kind, EndKind::Showdown2 | EndKind::Showdown3) {
            return None;
        }
        // The decisions on the path, from the root down.
        let mut path = Vec::new();
        let mut at = index;
        while let Some((parent, position)) = self.nodes[at].parent {
            if let NodeKind::Decision(d) = &self.nodes[parent].kind {
                path.push((parent, position, d.actor, self.folds_at(parent, position)));
            }
            at = parent;
        }
        path.reverse();
        let mut folders = Vec::new();
        for (i, &(parent, position, actor, fold)) in path.iter().enumerate() {
            if fold && !node.players.contains(&actor) {
                let mut actions: Vec<(usize, usize)> = path[..i]
                    .iter()
                    .filter(|p| p.2 == actor)
                    .map(|&(d, c, _, _)| (d, c))
                    .collect();
                actions.push((parent, position));
                folders.push(actions);
            }
        }
        Some(folders)
    }

    /// Brings the bunching effect up to the strategies as they are: the showdowns' tables ([`Self::refresh_tables`]) and
    /// the decisions' tilts ([`Self::refresh_tilts`]).
    pub(super) fn refresh_bunching(&mut self) -> Result<(), String> {
        if self.bunching != Bunching::Folded {
            return Ok(());
        }
        self.refresh_tables()?;
        self.refresh_shifts()?;
        self.refresh_tilts(0)?;
        Ok(())
    }

    /// A folder's range: the product of their actions' frequencies on the way (one action, the fold, for most folders: then
    /// the fold frequencies themselves).
    pub(super) fn folded_range(&self, actions: &[(usize, usize)]) -> Hands {
        let strategy = |&(d, child): &(usize, usize)| match &self.nodes[d].kind {
            NodeKind::Decision(d) => &d.strategy[child],
            NodeKind::End(_) => unreachable!("a folder's node is a decision"),
        };
        let mut range = strategy(actions.last().expect("a folder folded")).clone();
        for a in &actions[..actions.len() - 1] {
            for (r, f) in range.iter_mut().zip(strategy(a)) {
                *r *= f;
            }
        }
        range
    }

    /// Rebuilds the bunching tables of the two-way showdowns whose folders' fold ranges changed since
    /// the last refresh, on [`crate::resources::threads`] threads (each table on one thread, so the
    /// numbers do not depend on the thread count).
    fn refresh_tables(&mut self) -> Result<(), String> {
        let compat = self.setup.compat;
        // Ends with the same folders (the same fold actions on the way) share one table: one job per folder
        // set, then every end of the set takes the result.
        let mut jobs: Vec<(Folders, Vec<Hands>)> = Vec::new();
        let mut ends: Vec<(usize, usize)> = Vec::new();
        let mut job_of: HashMap<Folders, usize> = HashMap::new();
        for (index, node) in self.nodes.iter().enumerate() {
            let NodeKind::End(End { bunch: Some(b), .. }) = &node.kind else {
                continue;
            };
            if let Some(&j) = job_of.get(&b.folders) {
                ends.push((index, j));
                continue;
            }
            let folds: Vec<Hands> = b.folders.iter().map(|f| self.folded_range(f)).collect();
            // Rebuild when a folder's range moved by more than BUNCHING_REFRESH for some class since the
            // table was built (fictitious play moves the ranges by less every iteration).
            let moved = b.table.is_empty()
                || b.folds.len() != folds.len()
                || b.folds.iter().zip(&folds).any(|(old, new)| {
                    old.iter()
                        .zip(new)
                        .any(|(x, y)| (x - y).abs() > BUNCHING_REFRESH)
                });
            if moved {
                job_of.insert(b.folders.clone(), jobs.len());
                ends.push((index, jobs.len()));
                jobs.push((b.folders.clone(), folds));
            } else {
                job_of.insert(b.folders.clone(), usize::MAX);
            }
        }
        ends.retain(|&(_, j)| j != usize::MAX);
        if jobs.is_empty() {
            return Ok(());
        }
        let folds: Vec<&Vec<Hands>> = jobs.iter().map(|j| &j.1).collect();
        let built = built_tables(&folds, compat)?;
        for (index, j) in ends {
            let NodeKind::End(end) = &mut self.nodes[index].kind else {
                unreachable!()
            };
            let b = end.bunch.as_mut().expect("job for a bunched end");
            b.folds.clone_from(&jobs[j].1);
            b.table = Arc::clone(&built[j]);
            end.rebuild_two_way(compat)?;
        }
        Ok(())
    }
}
