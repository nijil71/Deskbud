/** A button that throws something away asks once more, in place: the first press turns it into the question,
 *  and after 3 seconds it is itself again. */
export function askTwice(b: HTMLElement, ask: string, go: () => void) {
  const was = b.innerHTML;
  let armed = 0;
  b.onclick = () => {
    if (armed) { clearTimeout(armed); armed = 0; go(); return; }
    b.textContent = ask;
    b.classList.add("sure");
    armed = window.setTimeout(() => { armed = 0; b.classList.remove("sure"); b.innerHTML = was; }, 3000);
  };
}
