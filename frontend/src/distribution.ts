// The Rust host also enforces channel restrictions at the command boundary.
export const microsoftStore =
  (globalThis as { __BATTERYHUB_STORE__?: boolean }).__BATTERYHUB_STORE__ === true
