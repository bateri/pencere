// Each page of the site that shows a document of the repository, as Markdown (src/lib/markdown.js):
// /kit/command.md is what /kit/command shows. llms.txt lists them.
import { MARKDOWN, markdown } from "../lib/markdown.js";

export const getStaticPaths = () =>
  MARKDOWN.map((page) => ({ params: { path: page.path }, props: { page } }));

export const GET = async ({ props, site }) =>
  new Response(await markdown(props.page, site), {
    headers: { "Content-Type": "text/markdown; charset=utf-8" },
  });
