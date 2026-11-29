// Each page of the site that shows a document of the repository, as Markdown (src/lib/markdown.js):
// /kit/command.md is what /kit/command shows, and /kit/components/list.md what the catalogue says of
// the list. llms.txt lists them.
import { CATALOGUE, MARKDOWN, markdown } from "../lib/markdown.js";

export const getStaticPaths = () => [
  ...MARKDOWN.map((page) => ({ params: { path: page.path }, props: { page } })),
  // The pages made of the catalogue: the library's components, and the elements no document is the page of.
  ...CATALOGUE.map((made) => ({ params: { path: made.path }, props: { made } })),
];

export const GET = async ({ props, site }) =>
  new Response(props.made ? props.made.markdown(site) : await markdown(props.page, site), {
    headers: { "Content-Type": "text/markdown; charset=utf-8" },
  });
