.DEFAULT_GOAL := help

VIEWER_DIR := apps/viewer

.PHONY: help install dev build preview test fmt

##@ General
help: ## List available commands
	@awk 'BEGIN { \
		FS = ":.*## "; \
		print "3D City\n\nUsage: make <target>"; \
	} \
	/^##@ / { printf "\n%s\n", substr($$0, 5) } \
	/^[a-zA-Z_-]+:.*## / { printf "  %-10s %s\n", $$1, $$2 }' $(MAKEFILE_LIST)

##@ Viewer
install: ## Install viewer dependencies
	npm --prefix $(VIEWER_DIR) ci

dev: ## Start the viewer development server
	npm --prefix $(VIEWER_DIR) run dev

build: ## Type-check and build the viewer
	npm --prefix $(VIEWER_DIR) run build

preview: build ## Build and preview the production viewer
	cd $(VIEWER_DIR) && npm exec -- vite preview

##@ Rust workspace
test: ## Run Rust workspace tests
	cargo test --workspace

fmt: ## Check Rust formatting
	cargo fmt --all -- --check
