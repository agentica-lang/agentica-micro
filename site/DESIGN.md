# agentica-micro site: design

The layout, search, outputs and highlighter come from the docs theme in
`site/themes/docs-theme` (`agentica-lang/docs-theme`). Its README lists the
site parameters and build steps. A style change belongs in the theme, followed
by a submodule update here.

## Site choices

- The title, tagline, description and base URL are in `site/hugo.toml`.
- The pages use plain English and link to each other by Markdown filename so
the links work on GitHub and on the published site.
- The site has no local layout overrides.
- The Pages workflow builds `site/` with Hugo and deploys it to GitHub Pages.
