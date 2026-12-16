// theta app: the Hand menu of the preflop page (tools on the whole solved hand and on the
// decision on screen). The preflop page calls these with its context:
//
//   ctx = {
//     run        solver.current: { spot, session, file, engine, locks, ... } (solve.js)
//     spot       the spot (args = the nash arguments, engine, seats, name)
//     path       the decision on screen ('[R250, F]'), node its view node, nodeName(path) without brackets
//     action     the action selected in the legend (index) or null
//     seats      seat labels; last the solver.view() result
//     handPath() the hand as a path operations take ('live:<id>' for a live Monte Carlo session,
//                or the file), or null
//     show(path, {fresh}) redraw a decision; refresh() the same decision afresh
//     board      the cards chosen for postflop decisions ('' = none)
//   }
//
//   handMenuItems(ctx)  items for the Hand ▾ menu (menu.js format)
//   nodeMenuItems(ctx)  extra items for the node menu (right-click on the grid or a line step)

export function handMenuItems(ctx) { // eslint-disable-line no-unused-vars
  return [];
}

export function nodeMenuItems(ctx) { // eslint-disable-line no-unused-vars
  return [];
}
