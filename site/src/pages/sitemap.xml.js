// The pages of the site, for a search engine: the home page, the pages of the site's map
// (src/docs.js), a page for each element and each component of the catalogue, and one for each module
// of the Lua library. Nothing is listed here.
import { PAGES, elementPath } from "../docs.js";
import catalog from "../data/catalog.json";
import { modulePath, modules } from "../lib/reference.js";

export const GET = ({ site }) => {
  const paths = [
    ...new Set([
      "",
      ...PAGES.map((page) => page.path),
      ...catalog.elements.map((element) => elementPath(element.name)),
      ...catalog.components.map((component) => `kit/components/${component.name}`),
      ...modules().modules.map((module) => modulePath(module.name)),
    ]),
  ];
  const urls = paths
    .map((path) => `  <url><loc>${new URL(`/${path}`, site).href}</loc></url>`)
    .join("\n");
  return new Response(
    `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${urls}\n</urlset>\n`,
    {
      headers: { "Content-Type": "application/xml; charset=utf-8" },
    },
  );
};
