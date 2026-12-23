// His drawing styles (src/buddy/rig.css), made ready to travel inside a standalone comic SVG.

/** Keep the rules that colour his parts: `.rig .x` becomes `.rg .x`, and the unscoped ones (.hair, .arm…,
 *  which style the outline's <use> copies) stay as they are. Rules about the rig's box on the page are
 *  left out. Comments must go: a "<" in one is invalid inside the SVG and would break the PNG export. */
export function comicRigCss(css: string): string {
  const out: string[] = [];
  for (const [, sel, body] of css.replace(/\/\*[\s\S]*?\*\//g, "").matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    const s = sel.trim();
    if (s.startsWith(".rig ")) out.push(`${s.replace(/\.rig /g, ".rg ")}{${body.trim()}}`);
    else if (/^\.[\w-]+$/.test(s) && s !== ".rig") out.push(`${s}{${body.trim()}}`);
  }
  return out.join("\n");
}
