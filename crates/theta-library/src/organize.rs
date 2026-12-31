//! Organising the two libraries: what HRC's bookmarked-ranges panel (`aE`
//! with its actions `aG`..`aT`, drop adapter `aL`, import `aX` and export
//! `aY`) and its Structure Manager (`StructureManagerEditor`, the handlers
//! `NewfolderHandler`, `DeleteHandler`, `CopyHandler2`, `PasteHandler2`, the
//! drop adapter `ej`, `ImportStructuresCommand`, `ExportStructuresCommand`)
//! do to the tree of folders: new category, rename, delete, move, copy,
//! paste, import and export.
//!
//! A node is addressed by its position: `""` is the library's root folder,
//! `"0.2"` the third sub-folder of its first sub-folder, and `"0.2#1"` the
//! second range (or structure) in that folder.

use crate::ranges::{parse_ranges, save_ranges, RangeFolder, SavedRange};
use crate::structure::{
    parse_structures, sanitize_name, save_structures, StructureFolder, TournamentStructure,
};

/// A folder of either library.
pub trait Folder: Sized + Clone {
    type Item: Clone;
    fn named(name: &str) -> Self;
    fn folders(&self) -> &Vec<Self>;
    fn folders_mut(&mut self) -> &mut Vec<Self>;
    fn items(&self) -> &Vec<Self::Item>;
    fn items_mut(&mut self) -> &mut Vec<Self::Item>;
    /// The name as stored, for marking a node while others move.
    fn raw_name(&mut self) -> &mut Option<String>;
    fn item_raw_name(item: &mut Self::Item) -> &mut Option<String>;
    /// `getName()`.
    fn name(&self) -> Option<String>;
    /// `setName(String)`.
    fn rename(&mut self, name: &str);
    fn rename_item(item: &mut Self::Item, name: &str);
    /// A new item as a library files it.
    fn copy_item(item: &Self::Item) -> Result<Self::Item, String> {
        Ok(item.clone())
    }
    fn parse(text: &str) -> Result<Self, String>;
    fn text(&self) -> String;
    /// Items in this folder and below.
    fn count(&self) -> usize {
        self.items().len() + self.folders().iter().map(Folder::count).sum::<usize>()
    }
}

impl Folder for RangeFolder {
    type Item = SavedRange;
    fn named(name: &str) -> Self {
        RangeFolder::new(name)
    }
    fn folders(&self) -> &Vec<Self> {
        &self.folders
    }
    fn folders_mut(&mut self) -> &mut Vec<Self> {
        &mut self.folders
    }
    fn items(&self) -> &Vec<SavedRange> {
        &self.ranges
    }
    fn items_mut(&mut self) -> &mut Vec<SavedRange> {
        &mut self.ranges
    }
    fn raw_name(&mut self) -> &mut Option<String> {
        &mut self.name
    }
    fn item_raw_name(item: &mut SavedRange) -> &mut Option<String> {
        &mut item.name
    }
    fn name(&self) -> Option<String> {
        self.name.clone()
    }
    fn rename(&mut self, name: &str) {
        self.name = Some(name.to_string());
    }
    fn rename_item(item: &mut SavedRange, name: &str) {
        item.name = Some(name.to_string());
    }
    fn parse(text: &str) -> Result<Self, String> {
        parse_ranges(text)
    }
    fn text(&self) -> String {
        save_ranges(self)
    }
}

impl Folder for StructureFolder {
    type Item = TournamentStructure;
    fn named(name: &str) -> Self {
        StructureFolder::new(name)
    }
    fn folders(&self) -> &Vec<Self> {
        &self.folders
    }
    fn folders_mut(&mut self) -> &mut Vec<Self> {
        &mut self.folders
    }
    fn items(&self) -> &Vec<TournamentStructure> {
        &self.structures
    }
    fn items_mut(&mut self) -> &mut Vec<TournamentStructure> {
        &mut self.structures
    }
    fn raw_name(&mut self) -> &mut Option<String> {
        &mut self.raw_name
    }
    fn item_raw_name(item: &mut TournamentStructure) -> &mut Option<String> {
        &mut item.raw_name
    }
    fn name(&self) -> Option<String> {
        StructureFolder::name(self)
    }
    fn rename(&mut self, name: &str) {
        self.raw_name = Some(sanitize_name(name));
    }
    fn rename_item(item: &mut TournamentStructure, name: &str) {
        item.set_name(name);
    }
    /// `TournamentStructure(TournamentStructure)`: stored under the name it is shown by.
    fn copy_item(item: &TournamentStructure) -> Result<TournamentStructure, String> {
        let name = item
            .name()
            .ok_or("a structure without a name cannot be copied (HRC fails there)")?;
        Ok(TournamentStructure {
            raw_name: Some(name),
            ..item.clone()
        })
    }
    fn parse(text: &str) -> Result<Self, String> {
        parse_structures(text)
    }
    fn text(&self) -> String {
        save_structures(self)
    }
}

/// The address of a folder, or of an item in one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    pub folders: Vec<usize>,
    pub item: Option<usize>,
}

impl Address {
    pub fn parse(text: &str) -> Result<Self, String> {
        let bad = || {
            format!("\"{text}\" is not an address (\"\" for the root, \"0.2\" for a folder, \"0.2#1\" for an item)")
        };
        let (path, item) = match text.split_once('#') {
            Some((path, item)) => (path, Some(item.parse::<usize>().map_err(|_| bad())?)),
            None => (text, None),
        };
        let folders = if path.is_empty() {
            Vec::new()
        } else {
            path.split('.')
                .map(|p| p.parse::<usize>().map_err(|_| bad()))
                .collect::<Result<_, _>>()?
        };
        Ok(Address { folders, item })
    }

    pub fn text(&self) -> String {
        let path: Vec<String> = self.folders.iter().map(|i| i.to_string()).collect();
        match self.item {
            Some(item) => format!("{}#{item}", path.join(".")),
            None => path.join("."),
        }
    }

    fn is_root(&self) -> bool {
        self.folders.is_empty() && self.item.is_none()
    }

    /// The folder that holds the node.
    fn parent(&self) -> Address {
        match self.item {
            Some(_) => Address {
                folders: self.folders.clone(),
                item: None,
            },
            None => Address {
                folders: self.folders[..self.folders.len().saturating_sub(1)].to_vec(),
                item: None,
            },
        }
    }
}

fn folder_at<'a, F: Folder>(root: &'a mut F, path: &[usize]) -> Result<&'a mut F, String> {
    let mut at = root;
    for (depth, &i) in path.iter().enumerate() {
        let count = at.folders().len();
        at = at.folders_mut().get_mut(i).ok_or_else(|| {
            let shown: Vec<String> = path[..=depth].iter().map(|p| p.to_string()).collect();
            format!(
                "no folder \"{}\" (the folder above has {count})",
                shown.join(".")
            )
        })?;
    }
    Ok(at)
}

fn check<F: Folder>(root: &mut F, address: &Address) -> Result<(), String> {
    let folder = folder_at(root, &address.folders)?;
    match address.item {
        Some(i) if i >= folder.items().len() => Err(format!("no item \"{}\"", address.text())),
        _ => Ok(()),
    }
}

/// The folder new things go into when `selected` is the selection (`aP`,
/// `NewfolderHandler`): a folder itself, the folder of an item, the root for none.
fn current_folder(selected: Option<&Address>) -> Vec<usize> {
    selected.map_or_else(Vec::new, |a| a.folders.clone())
}

/// "New Category". Ranges: a folder at the end of the current folder.
/// Structures: the same, whether a folder or a structure is selected.
pub fn new_folder<F: Folder>(
    root: &mut F,
    selected: Option<&Address>,
    name: &str,
    _at_start_for_item: bool,
) -> Result<Address, String> {
    if let Some(selected) = selected {
        check(root, selected)?;
    }
    let path = current_folder(selected);
    let parent = folder_at(root, &path)?;
    let mut folders = path;
    folders.push(parent.folders().len());
    parent.folders_mut().push(F::named(name));
    Ok(Address {
        folders,
        item: None,
    })
}

/// "Add Current Range" / "New Structure": into the current folder; with
/// `after_selected` (structures) right after a selected item.
pub fn add_item<F: Folder>(
    root: &mut F,
    selected: Option<&Address>,
    item: F::Item,
    after_selected: bool,
) -> Result<Address, String> {
    if let Some(selected) = selected {
        check(root, selected)?;
    }
    let path = current_folder(selected);
    let parent = folder_at(root, &path)?;
    let index = match selected.and_then(|s| s.item) {
        Some(i) if after_selected => i + 1,
        _ => parent.items().len(),
    };
    parent.items_mut().insert(index, item);
    Ok(Address {
        folders: path,
        item: Some(index),
    })
}

/// "Rename". HRC's dialogs want 1 to 100 characters.
pub fn rename<F: Folder>(root: &mut F, address: &Address, name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("Enter a name.".into());
    }
    if name.encode_utf16().count() > 100 {
        return Err("Name is too long.".into());
    }
    check(root, address)?;
    let folder = folder_at(root, &address.folders)?;
    match address.item {
        Some(i) => F::rename_item(&mut folder.items_mut()[i], name),
        None => folder.rename(name),
    }
    Ok(())
}

/// "Delete": the selection from its last entry to its first; the root stays.
pub fn delete<F: Folder>(root: &mut F, addresses: &[Address]) -> Result<usize, String> {
    for a in addresses {
        check(root, a)?;
    }
    // By position, so that removing one does not move another: deepest and last first.
    let mut sorted: Vec<&Address> = addresses.iter().filter(|a| !a.is_root()).collect();
    sorted.sort_by(|a, b| {
        (b.folders.len() + usize::from(b.item.is_some()))
            .cmp(&(a.folders.len() + usize::from(a.item.is_some())))
            .then(b.folders.cmp(&a.folders))
            .then(b.item.cmp(&a.item))
    });
    sorted.dedup();
    let mut removed = 0;
    for a in sorted {
        match a.item {
            Some(i) => {
                folder_at(root, &a.folders)?.items_mut().remove(i);
            }
            None => {
                let (last, above) = a.folders.split_last().expect("not the root");
                folder_at(root, above)?.folders_mut().remove(*last);
            }
        }
        removed += 1;
    }
    Ok(removed)
}

/// Where a dragged selection is dropped (`ViewerDropAdapter`'s location).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    Before,
    After,
    On,
}

const MARK: &str = "\u{1}pie-moving-";

fn find<F: Folder>(root: &mut F, mark: &str, path: &mut Vec<usize>) -> Option<Address> {
    if root.raw_name().as_deref() == Some(mark) {
        return Some(Address {
            folders: path.clone(),
            item: None,
        });
    }
    for i in 0..root.items().len() {
        if F::item_raw_name(&mut root.items_mut()[i]).as_deref() == Some(mark) {
            return Some(Address {
                folders: path.clone(),
                item: Some(i),
            });
        }
    }
    for i in 0..root.folders().len() {
        path.push(i);
        if let Some(found) = find(&mut root.folders_mut()[i], mark, path) {
            return Some(found);
        }
        path.pop();
    }
    None
}

fn name_of<'a, F: Folder>(
    root: &'a mut F,
    address: &Address,
) -> Result<&'a mut Option<String>, String> {
    let folder = folder_at(root, &address.folders)?;
    Ok(match address.item {
        Some(i) => F::item_raw_name(&mut folder.items_mut()[i]),
        None => folder.raw_name(),
    })
}

/// A node on its way to its new place.
enum Node<F: Folder> {
    Item(F::Item),
    Folder(F),
}

fn remove_at<F: Folder>(root: &mut F, address: &Address) -> Result<(), String> {
    match address.item {
        Some(i) => {
            folder_at(root, &address.folders)?.items_mut().remove(i);
        }
        None => {
            let (last, above) = address
                .folders
                .split_last()
                .ok_or("the root cannot be removed")?;
            folder_at(root, above)?.folders_mut().remove(*last);
        }
    }
    Ok(())
}

/// Drag and drop (`aL.performDrop`, `ej.performDrop`): each node of the
/// selection in turn goes to its new place as it is.
///
/// * an item on a folder: to the end of that folder; before or after a
///   folder: to the end of the folder above it;
/// * an item before or after an item: to that place in its folder;
/// * a folder on, before or after an item: to the end of the item's folder;
/// * a folder on a folder: to the end of it; before or after: to that place
///   in the folder above.
///
/// A folder is not moved into itself or below itself; such a folder is
/// skipped. A node selected together with a folder above it moves with that folder only.
/// Returns how many nodes were dropped.
pub fn move_nodes<F: Folder>(
    root: &mut F,
    selection: &[Address],
    target: &Address,
    position: Position,
) -> Result<usize, String> {
    for a in selection.iter().chain([target]) {
        check(root, a)?;
    }
    if selection.iter().any(Address::is_root) {
        return Err("the library's root cannot be moved".into());
    }
    if target.is_root() && position != Position::On {
        return Err("nothing can be put before or after the root".into());
    }
    if target.item.is_some() && selection[..selection.len().saturating_sub(1)].contains(target) {
        return Err("the node dropped on is part of the selection and not its last node".into());
    }
    // A node inside a selected folder goes with the folder.
    let inside = |a: &Address| {
        selection
            .iter()
            .any(|f| f.item.is_none() && f != a && a.folders.starts_with(&f.folders))
    };
    // Positions change with every move: the nodes are marked by name and found again.
    let mut marked: Vec<(String, Option<String>)> = Vec::new();
    let mut mark = |root: &mut F, address: &Address| -> Result<String, String> {
        let name = name_of(root, address)?;
        if let Some(old) = name.as_deref().filter(|n| n.starts_with(MARK)) {
            return Ok(old.to_string());
        }
        let token = format!("{MARK}{}", marked.len());
        marked.push((token.clone(), name.replace(token.clone())));
        Ok(token)
    };
    let target_mark = mark(root, target)?;
    let marks: Vec<String> = selection
        .iter()
        .filter(|a| !inside(a))
        .map(|a| mark(root, a))
        .collect::<Result<_, _>>()?;
    let own_name = |token: &str| {
        marked
            .iter()
            .find(|(t, _)| t == token)
            .and_then(|(_, n)| n.clone())
    };
    let mut moved = 0;
    for token in &marks {
        // A node given twice has moved the first time.
        let Some(from) = find(root, token, &mut Vec::new()) else {
            continue;
        };
        let folder = folder_at(root, &from.folders)?;
        let node = match from.item {
            Some(i) => Node::Item(folder.items()[i].clone()),
            None => Node::Folder(folder.clone()),
        };
        let Some(to) = find(root, &target_mark, &mut Vec::new()) else {
            continue;
        };
        let is_item = matches!(node, Node::Item(_));
        if !is_item && to.folders.starts_with(&from.folders) {
            // Into itself or below itself.
            continue;
        }
        // The place: a folder, and an index among its items or folders (`None`: at the end).
        let (into, index): (Vec<usize>, Option<usize>) = match (is_item, to.item, position) {
            (true, None, Position::On) => (to.folders.clone(), None),
            (true, None, _) => (to.parent().folders, None),
            (true, Some(i), Position::After) => (to.folders.clone(), Some(i + 1)),
            (true, Some(i), _) => (to.folders.clone(), Some(i)),
            (false, Some(_), _) => (to.folders.clone(), None),
            (false, None, Position::On) => (to.folders.clone(), None),
            (false, None, Position::After) => (
                to.parent().folders,
                Some(to.folders[to.folders.len() - 1] + 1),
            ),
            (false, None, Position::Before) => {
                (to.parent().folders, Some(to.folders[to.folders.len() - 1]))
            }
        };
        // The original gets another mark, so that it is found after the node is at its new place.
        let dead = format!("{token}-original");
        *name_of(root, &from)? = Some(dead.clone());
        let parent = folder_at(root, &into)?;
        match node {
            Node::Item(mut item) => {
                *F::item_raw_name(&mut item) = own_name(token);
                let at = index.unwrap_or(parent.items().len());
                parent.items_mut().insert(at, item);
            }
            Node::Folder(mut folder) => {
                *folder.raw_name() = own_name(token);
                let at = index.unwrap_or(parent.folders().len());
                parent.folders_mut().insert(at, folder);
            }
        }
        if let Some(gone) = find(root, &dead, &mut Vec::new()) {
            remove_at(root, &gone)?;
        }
        moved += 1;
    }
    // Names back on whatever still carries a mark (the target, nodes that were skipped).
    for (token, name) in &marked {
        while let Some(found) = find(root, token, &mut Vec::new()) {
            *name_of(root, &found)? = name.clone();
        }
    }
    Ok(moved)
}

/// The folder a selection becomes on HRC's clipboard and in an export
/// (`aE.c()`, `StructureManagerEditor.a()`, `writeRanges(File, List, String)`):
/// its ranges or structures and its folders under `name`.
pub fn gather<F: Folder>(root: &mut F, selection: &[Address], name: &str) -> Result<F, String> {
    let mut out = F::named(name);
    for a in selection {
        check(root, a)?;
        let folder = folder_at(root, &a.folders)?;
        match a.item {
            Some(i) => out.items_mut().push(folder.items()[i].clone()),
            None => out.folders_mut().push(folder.clone()),
        }
    }
    Ok(out)
}

/// "Copy": the clipboard text. The ranges panel puts a single selected
/// folder there as it is and everything else under a folder "Copied
/// Selection"; the Structure Manager always wraps (`wrap_single_folder`).
pub fn copy_text<F: Folder>(
    root: &mut F,
    selection: &[Address],
    wrap_single_folder: bool,
) -> Result<String, String> {
    if selection.is_empty() {
        return Err("nothing is selected".into());
    }
    if let [only] = selection {
        if only.item.is_none() && !wrap_single_folder {
            check(root, only)?;
            return Ok(folder_at(root, &only.folders)?.text());
        }
    }
    Ok(gather(root, selection, "Copied Selection")?.text())
}

/// "Paste" of a folder in JSON (`aE.e()`, `PasteHandler2`): the content of a
/// "Copied Selection" goes into the current folder, folders first; any other
/// folder goes in whole. Returns the number of items added.
pub fn paste<F: Folder>(
    root: &mut F,
    selected: Option<&Address>,
    text: &str,
) -> Result<usize, String> {
    if let Some(selected) = selected {
        check(root, selected)?;
    }
    let pasted = F::parse(text)?;
    let count = pasted.count();
    let into = folder_at(root, &current_folder(selected))?;
    if pasted.name().as_deref() == Some("Copied Selection") {
        into.folders_mut().extend(pasted.folders().iter().cloned());
        into.items_mut().extend(pasted.items().iter().cloned());
    } else {
        into.folders_mut().push(pasted);
    }
    Ok(count)
}

/// "Import Ranges" (`aX`): the file's folder is added to the root as it is.
/// One without a name or with an empty one is called "Imported".
pub fn import_ranges(root: &mut RangeFolder, text: &str) -> Result<usize, String> {
    let mut imported = parse_ranges(text)?;
    if imported.name.as_deref().is_none_or(str::is_empty) {
        imported.name = Some("Imported".into());
    }
    let count = imported.ranges_count();
    root.folders.push(imported);
    Ok(count)
}

/// "Import Structures" (`ImportStructuresCommand`) for the files of one
/// dialog, in order. A file whose folder is called `/` or `Custom` becomes
/// the folder "Imported", or is emptied into an existing one; any other
/// folder goes into "Imported" whole.
pub fn import_structures(root: &mut StructureFolder, texts: &[String]) -> Result<usize, String> {
    let files: Vec<StructureFolder> = texts
        .iter()
        .map(|t| parse_structures(t))
        .collect::<Result<_, _>>()?;
    let mut count = 0;
    for file in files {
        count += file.structure_count();
        if file.raw_name.is_none() {
            return Err("a file's folder has no name (HRC fails there)".into());
        }
        if root.folders.iter().any(|f| f.raw_name.is_none()) {
            return Err("a folder of the library has no name (HRC fails there)".into());
        }
        let plain = matches!(file.name().as_deref(), Some("/") | Some("Custom"));
        let mut file = filed(file)?;
        let named = |f: &StructureFolder| f.name().as_deref() == Some("Imported");
        if !root.folders.iter().any(named) {
            root.folders.push(StructureFolder::new("Imported"));
        }
        let imported = root
            .folders
            .iter_mut()
            .find(|f| named(f))
            .expect("there or just added");
        if plain {
            imported.structures.append(&mut file.structures);
            imported.folders.append(&mut file.folders);
        } else {
            imported.folders.push(file);
        }
    }
    Ok(count)
}

/// An imported folder with every structure in it and below as a library files it.
fn filed(folder: StructureFolder) -> Result<StructureFolder, String> {
    Ok(StructureFolder {
        structures: folder
            .structures
            .iter()
            .map(StructureFolder::copy_item)
            .collect::<Result<_, _>>()?,
        folders: folder
            .folders
            .into_iter()
            .map(filed)
            .collect::<Result<_, _>>()?,
        ..folder
    })
}

/// What "Export" writes for a selection. Ranges (`aY`): several nodes go
/// under a folder with the name the dialog asks for (default "Custom
/// Folder"); one range under a folder `/`; one folder as it is; nothing
/// selected is the whole library. Structures (`ExportStructuresCommand`)
/// export the first selected node only (`first_only`).
pub fn export<F: Folder>(
    root: &mut F,
    selection: &[Address],
    name: Option<&str>,
    first_only: bool,
) -> Result<F, String> {
    let selection = if first_only {
        &selection[..selection.len().min(1)]
    } else {
        selection
    };
    match selection {
        [] => Ok(root.clone()),
        [one] => {
            check(root, one)?;
            let folder = folder_at(root, &one.folders)?;
            Ok(match one.item {
                Some(i) => {
                    let mut out = F::named("/");
                    out.items_mut().push(folder.items()[i].clone());
                    out
                }
                None => folder.clone(),
            })
        }
        many => gather(root, many, name.unwrap_or("Custom Folder")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> RangeFolder {
        parse_ranges(
            r#"{"name":"Custom","folders":[
                {"name":"6max","folders":[{"name":"deep","folders":[],"ranges":[{"name":"x","range":"AA"}]}],
                 "ranges":[{"name":"UTG","range":"22+"},{"name":"empty","range":""},{"name":"BU","range":"A2s+"}]},
                {"name":"HU","folders":[],"ranges":[{"name":"SB","range":"100.0%"}]}],
              "ranges":[{"name":"top","range":"KK+"}]}"#,
        )
        .unwrap()
    }

    fn names(folder: &RangeFolder) -> String {
        let ranges: Vec<String> = folder
            .ranges
            .iter()
            .map(|r| r.name.clone().unwrap_or_default())
            .collect();
        let folders: Vec<String> = folder
            .folders
            .iter()
            .map(|f| format!("{}{}", f.name.clone().unwrap_or_default(), names(f)))
            .collect();
        format!("[{}|{}]", ranges.join(","), folders.join(","))
    }

    fn a(text: &str) -> Address {
        Address::parse(text).unwrap()
    }

    #[test]
    fn organise() {
        let mut lib = library();
        assert_eq!(names(&lib), "[top|6max[UTG,empty,BU|deep[x|]],HU[SB|]]");
        new_folder(&mut lib, Some(&a("1")), "New Category", false).unwrap();
        rename(&mut lib, &a("1.0"), "limps").unwrap();
        rename(&mut lib, &a("0#0"), "UTG open").unwrap();
        assert_eq!(
            names(&lib),
            "[top|6max[UTG open,empty,BU|deep[x|]],HU[SB|limps[|]]]"
        );
        // A range before another, and two ranges onto a folder.
        move_nodes(&mut lib, &[a("0#2")], &a("0#0"), Position::Before).unwrap();
        assert_eq!(
            names(&lib),
            "[top|6max[BU,UTG open,empty|deep[x|]],HU[SB|limps[|]]]"
        );
        move_nodes(&mut lib, &[a("#0"), a("0#0")], &a("1.0"), Position::On).unwrap();
        assert_eq!(
            names(&lib),
            "[|6max[UTG open,empty|deep[x|]],HU[SB|limps[top,BU|]]]"
        );
        // A folder moves with all it has; it cannot go below itself.
        assert_eq!(
            move_nodes(&mut lib, &[a("0")], &a("0.0"), Position::On).unwrap(),
            0
        );
        assert_eq!(
            move_nodes(&mut lib, &[a("0")], &a("1"), Position::After).unwrap(),
            1
        );
        assert_eq!(
            names(&lib),
            "[|HU[SB|limps[top,BU|]],6max[UTG open,empty|deep[x|]]]"
        );
        assert_eq!(delete(&mut lib, &[a("0.0#0"), a("1.0"), a("")]).unwrap(), 2);
        assert_eq!(names(&lib), "[|HU[SB|limps[BU|]],6max[UTG open,empty|]]");
        // Copy and paste, export and import.
        let text = copy_text(&mut lib, &[a("0#0"), a("1")], false).unwrap();
        assert_eq!(paste(&mut lib, Some(&a("0.0")), &text).unwrap(), 3);
        assert_eq!(
            names(&lib),
            "[|HU[SB|limps[BU,SB|6max[UTG open,empty|]]],6max[UTG open,empty|]]"
        );
        let exported = export(&mut lib, &[a("1#0")], None, false).unwrap();
        assert_eq!(names(&exported), "[UTG open|]");
        assert_eq!(exported.name.as_deref(), Some("/"));
        assert_eq!(import_ranges(&mut lib, &save_ranges(&exported)).unwrap(), 1);
        assert_eq!(lib.folders[2].name.as_deref(), Some("/"));
        assert!(rename(&mut lib, &a("5"), "x").is_err() && rename(&mut lib, &a("0"), "").is_err());
    }

    #[test]
    fn structures() {
        let one = |name: &str| {
            format!(
                r#"{{"name":"{name}","folders":[],"structures":[{{"name":"A $","prizes":{{"1":100.0}}}}]}}"#
            )
        };
        let mut lib = StructureFolder::new("Custom");
        // The first plain file becomes "Imported"; the second is emptied into it; a named one goes in whole.
        assert_eq!(import_structures(&mut lib, &[one("/")]).unwrap(), 1);
        assert_eq!(import_structures(&mut lib, &[one("Custom")]).unwrap(), 1);
        assert_eq!(import_structures(&mut lib, &[one("Mine")]).unwrap(), 1);
        let imported = &lib.folders[0];
        assert_eq!(
            (
                imported.name().as_deref(),
                imported.structures.len(),
                imported.folders.len()
            ),
            (Some("Imported"), 2, 1)
        );
        // Imported structures are stored under the names they are shown by.
        assert_eq!(imported.structures[1].raw_name.as_deref(), Some("A USD"));
        let at = new_folder(&mut lib, Some(&a("0#1")), "New Category", true).unwrap();
        assert_eq!(at, a("0.1"));
    }
}
