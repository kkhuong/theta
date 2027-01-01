// Where a solve ran (its `run` block), as a short label and what it says on hover. Words alone: tests/page_settings.mjs.

/** { text, kind, tip }: GPU, CPU and GPU, or the CPU with why where a GPU is there: not usable, being measured, measured slower, or a
 *  kind of solve this computer has not measured. null: nothing to say (a computer without a GPU).
 *  @param {{ device?: string, device_note?: string | null, device_warning?: string | null, gpu_kernel?: string, gpu_share?: number | null } | null | undefined} run */
export function deviceLabel(run) {
  if (!run) return null;
  const note = run.device_note || '';
  if (run.device === 'gpu') return { text: 'GPU', kind: 'accent', tip: [run.gpu_kernel ? `Kernel ${run.gpu_kernel}` : '', note].filter(Boolean).join('\n') };
  if (run.device === 'both') return { text: 'CPU+GPU', kind: 'accent', tip: [run.gpu_share == null ? '' : `GPU share ${Number(run.gpu_share).toFixed(2)}`, note].filter(Boolean).join('\n') };
  if (run.device_warning) return { text: 'CPU, GPU unavailable', kind: 'warn', tip: run.device_warning };
  if (note.startsWith('CPU while the GPU is being measured') || note.includes('; it is being measured in the background')) return { text: 'CPU, GPU being measured', kind: '', tip: note };
  if (note.includes('not measured on this machine')) return { text: 'CPU, GPU not measured', kind: '', tip: note };
  if (note.startsWith('CPU: measured')) return { text: 'CPU', kind: '', tip: note };
  return null;
}
