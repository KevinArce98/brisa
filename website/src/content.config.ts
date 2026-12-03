import { defineCollection } from 'astro:content';
import { file } from 'astro/loaders';
import { z } from 'astro/zod';

const benchmarks = defineCollection({
  loader: file('src/data/benchmarks.json'),
  schema: z.object({
    unit: z.string(),
    decimals: z.number(),
    terminal: z.number(),
    iterm: z.number(),
    brisa: z.number(),
    itermCaveat: z.boolean().default(false),
  }),
});

export const collections = { benchmarks };
