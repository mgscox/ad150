// uBlock Origin's default lists, as arguments for the app.
import { join } from "node:path";

const kinds = {
  "--filter-list": ["easylist", "easyprivacy", "urlhaus"],
  "--trusted-list": ["ublock-filters", "ublock-privacy", "ublock-unbreak", "ublock-quick-fixes", "ublock-badware"],
  "--hosts-list": ["peter-lowe"],
};
export const lists = Object.entries(kinds).flatMap(([flag, names]) =>
  names.flatMap((name) => [flag, join(import.meta.dirname, `../../app/lists/${name}.txt`)]));
