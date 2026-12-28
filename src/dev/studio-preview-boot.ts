export {};
const q = new URLSearchParams(location.search);
if (q.get("preview") !== "1") {
  q.set("preview", "1");
  location.replace(`${location.pathname}?${q}`);
} else {
  await import("../studio/studio");
}
