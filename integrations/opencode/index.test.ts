import assert from "node:assert/strict";
import { resolve } from "node:path";
import { test } from "node:test";

import modern from "./index.ts";
import type { Context, Skill } from "./index.ts";
import legacy from "./v1.ts";

await test("legacy config preserves existing paths and adds the package once", async () => {
  const config = { skills: { paths: ["existing"] } };
  const hook = await legacy();
  await hook.config(config);
  await hook.config(config);
  assert.deepEqual(config.skills.paths, ["existing", resolve(import.meta.dirname, "../../skills")]);
});

await test("both modern skills use package paths and register once", async () => {
  const skills = new Map<string, Skill>();
  const context: Context = {
    skill: {
      transform(apply) {
        apply({ get: (id) => skills.get(id), add: (skill) => skills.set(skill.id, skill) });
      },
    },
  };
  await modern.setup(context);
  const original = skills.get("revayat-subtitle");
  await modern.setup(context);
  assert.equal(skills.get("revayat-subtitle"), original);
  assert.deepEqual([...skills.keys()], ["revayat-subtitle", "revayat-subtitle-sync"]);
  for (const [name, skill] of skills) {
    assert.equal(skill.path, resolve(import.meta.dirname, "../../skills", name, "SKILL.md"));
    assert.match(skill.content, /^#/);
    assert.ok(skill.description);
  }
});
