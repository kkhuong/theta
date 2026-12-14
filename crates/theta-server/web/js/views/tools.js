// The Tools menu. A tool is a view of its own in a workspace tab:
//
//   registerTool({ id: 'ranges', title: 'Range Equity', order: 10, init: (operations, root) => {} });
//
// adds the menu entry and opens `tool:<id>` tabs; init fills `root` once.

import { registerCommand } from '../commands.js';
import { h } from '../dom.js';
import { openTab, registerView } from '../workspace.js';
import { libraryTool } from './library-manager.js';
import { initBubble } from './tool-bubble.js';
import { initConsole } from './tool-console.js';
import { initIcm } from './tool-icm.js';
import { initRanges } from './tool-ranges.js';

const tools = new Map();

export function registerTool(tool) {
  tools.set(tool.id, tool);
  registerCommand({
    id: `tools.${tool.id}`, title: tool.title, menu: 'Tools', group: tool.group ?? 1, order: tool.order ?? 100, description: tool.description,
    run: () => openTab({ kind: 'tool', id: `tool:${tool.id}`, params: { tool: tool.id } }),
  });
}

export const toolList = () => [...tools.values()].sort((a, b) => (a.order ?? 100) - (b.order ?? 100));

export function registerTools(operations) {
  registerView('tool', {
    title: (params) => tools.get(params.tool)?.title || 'Tool',
    create(tab) {
      const tool = tools.get(tab.params.tool);
      const el = h('div', { class: 'tool-view' });
      if (!tool) el.append(h('div', { class: 'error' }, h('strong', null, 'Error'), ` There is no tool "${tab.params.tool}".`));
      else tool.init(operations, el);
      return { el };
    },
  });
  registerTool({ id: 'ranges', title: 'Range Equity', order: 10, description: 'Two or three ranges, their all-in equity, the outcomes and the equity of each hand', init: initRanges });
  registerTool({ id: 'structures', title: 'Structure Manager', order: 12, description: 'Browse the built-in tournament structures; edit, organise, import and export your own', init: libraryTool('structures') });
  registerTool({ id: 'savedranges', title: 'Saved Ranges', order: 14, description: 'The library of bookmarked ranges: categories, import and export', init: libraryTool('ranges') });
  registerTool({ id: 'bubble', title: 'Bubble Factors', order: 22, description: 'Bubble factors and risk premiums for stacks and a prize structure, without a hand', init: initBubble });
  registerTool({ id: 'icm', title: 'ICM Calculator', order: 20, description: 'Tournament equity of each stack for a prize structure', init: initIcm });
  registerTool({ id: 'console', title: 'API Console', order: 90, group: 9, description: 'Run any operation of the API with JSON arguments', init: initConsole });
}
