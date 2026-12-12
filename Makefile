# Rust work uses the justfile. This Makefile is only for the docs site
# because docs-theme calls `make site` for each release.

DART_SASS ?= $(HOME)/.local/opt/dart-sass

.PHONY: site site-serve site-sass site-versions

site site-serve site-sass: export PATH := $(DART_SASS):$(PATH)

THEME := site/themes/docs-theme

site-sass:
	@test -e $(THEME)/hugo.toml || { echo "The site needs its theme: git submodule update --init $(THEME)" >&2; exit 1; }
	@command -v sass >/dev/null || { echo "The site needs Dart Sass: put its sass on PATH or in $(DART_SASS) (pinned version in .github/workflows/pages.yml)" >&2; exit 1; }

$(THEME)/highlight/node_modules: $(THEME)/highlight/package.json $(THEME)/highlight/package-lock.json
	npm ci --prefix $(THEME)/highlight --ignore-scripts --no-audit --no-fund
	touch $@

site: site-sass $(THEME)/highlight/node_modules
	hugo --cleanDestinationDir --source site --panicOnWarning $(HUGO_FLAGS)
	node $(THEME)/highlight/highlight.mjs site/public
	@bad=0; for f in $$(find site/public -name index.html); do n=$$(grep -o '<h1' $$f | wc -l); [ $$n -eq 1 ] || { echo "$$f has $$n h1" >&2; bad=1; }; done; [ $$bad -eq 0 ]

site-serve: site-sass
	hugo server --source site

SITE_BASE_URL ?= http://localhost:8000/

site-versions:
	python3 -I site/themes/docs-theme/tools/site_versions.py build --dev last --base-url $(SITE_BASE_URL)
