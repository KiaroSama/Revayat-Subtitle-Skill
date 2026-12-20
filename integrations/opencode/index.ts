import { readFile } from "node:fs/promises";
import { isAbsolute, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const directory = fileURLToPath(new URL("../../skills", import.meta.url));
const names = ["revayat-subtitle", "revayat-subtitle-sync"];

interface Config {
  skills?: { paths?: Array<string> };
}

export async function RevayatPlugin() {
  return {
    async config(config: Config) {
      const skills = (config.skills ??= {});
      const paths = (skills.paths ??= []);
      if (!paths.some((path) => isAbsolute(path) && resolve(path) === directory)) {
        paths.push(directory);
      }
    },
  };
}

export interface Skill {
  id: string;
  name: string;
  description: string;
  path: string;
  content: string;
}

interface Editor {
  get(id: string): Skill | undefined;
  add(skill: Skill): void;
}

export interface Context {
  skill: {
    transform(apply: (draft: Editor) => void): void | Promise<void>;
  };
}

export default {
  id: names[0],
  server: RevayatPlugin,
  async setup(ctx: Context) {
    const definitions = await Promise.all(
      names.map(async (name): Promise<Skill> => {
        const path = join(directory, name, "SKILL.md");
        const text = (await readFile(path, "utf8")).replaceAll("\r\n", "\n");
        const header = /^---\n([\s\S]*?)\n---\n/.exec(text);
        const description = header && /^description: (.+)$/m.exec(header[1])?.[1];
        if (!header || !description || !header[1].split("\n").includes(`name: ${name}`)) {
          throw new Error(`Invalid name or description in ${path}`);
        }
        return {
          id: name,
          name,
          description,
          path,
          content: text.slice(header[0].length).trimStart(),
        };
      }),
    );
    await ctx.skill.transform((draft) => {
      for (const skill of definitions) {
        if (!draft.get(skill.id)) {
          draft.add(skill);
        }
      }
    });
  },
};
