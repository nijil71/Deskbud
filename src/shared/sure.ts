/** A button that throws something away asks once more, in place: the first press turns it into the question,
 *  and after 3 seconds it is itself again. */
export function askTwice(button: HTMLElement, question: string, run: () => void): void {
  const originalHtml = button.innerHTML;
  let armedTimer = 0;
  function reset(): void {
    window.clearTimeout(armedTimer);
    armedTimer = 0;
    button.classList.remove("sure");
    button.innerHTML = originalHtml;
  }
  function handleConfirmation(): void {
    if (armedTimer) { reset(); run(); return; }
    button.textContent = question;
    button.classList.add("sure");
    armedTimer = window.setTimeout(reset, 3000);
  }
  button.onclick = handleConfirmation;
}
