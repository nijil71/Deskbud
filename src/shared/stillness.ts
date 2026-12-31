// How much he moves. Windows' "Animation effects" (Settings → Accessibility → Visual effects) reaches the
// page as prefers-reduced-motion; Settings → Him → What he does can overrule it either way.
export type Motion = "windows" | "less" | "full";

let mode: Motion = "windows";
const query = typeof matchMedia === "function" ? matchMedia("(prefers-reduced-motion: reduce)") : null;

export function setMotion(m: Motion | undefined) { mode = m === "less" || m === "full" ? m : "windows"; }

/** He keeps still: sits, reacts briefly to what matters, and never roams, dances or plays on his own. */
export const still = () => mode === "less" || (mode === "windows" && !!query?.matches);

/** Windows' setting changed while he's running. */
export const onMotionChange = (cb: () => void) => query?.addEventListener("change", cb);
