// A throwaway project on the repo's scripted model, for the Rust checks (tests/live.rs). It reuses
// the Electron app's fixture so the isolation env lives in one place per product (CLAUDE.md rule 5);
// when niti-app is retired, its fixture moves here.
//   bun scripts/fixture.ts   → one JSON line {project, state, env}, then waits for stdin to close
import { fixture } from "../../niti-app/scripts/fixture";

const fx = await fixture();
console.log(JSON.stringify({ project: fx.project, state: fx.state, env: fx.env }));
for await (const _ of Bun.stdin.stream()) {
  /* keep the fake model up until the test closes our stdin */
}
fx.stop();
process.exit(0);
