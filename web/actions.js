// Action manifest parsing for the arm-rs game appliance.
//
// The guest is the authority on what is valid right now. After each screen it
// may emit a hidden OSC sequence:
//
//   ESC ] 777 ; <token>|<label> ; <token>|<label> ; ... BEL
//
// This module only turns that payload into `{ token, label }` entries. It is
// deliberately DOM-free so the browser and a plain Node check can share it.

export function parseActions(payload) {
  const entries = [];
  if (typeof payload !== "string") return entries;
  for (const field of payload.split(";")) {
    const part = field.trim();
    if (!part) continue;
    const bar = part.indexOf("|");
    const token = (bar === -1 ? part : part.slice(0, bar)).trim();
    if (!token) continue;
    const label = (bar === -1 ? token : part.slice(bar + 1)).trim() || token;
    entries.push({ token, label });
  }
  return entries;
}
