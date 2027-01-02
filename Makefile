.DEFAULT_GOAL := help

VIEWER_DIR := apps/viewer
CITY ?= vancouver
DATA_ARGS = "$(CITY)" $(if $(FOOTPRINTS),--footprints "$(FOOTPRINTS)") $(if $(filter 1,$(DRY_RUN)),--dry-run)

.PHONY: help install dev build preview map-assets process test coverage fmt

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

map-assets: ## Prepare map assets for CITY (DRY_RUN=1 to check)
	$(if $(filter 1,$(DRY_RUN)),,cargo build --release -p city-processor)
	python3 -B scripts/prepare-coverage.py $(DATA_ARGS)

##@ Data
process: ## Process downloaded LiDAR ZIPs for CITY (DRY_RUN=1 to check)
	$(if $(filter 1,$(DRY_RUN)),,cargo build --release -p city-processor)
	python3 -B scripts/process-lidar-batch.py $(DATA_ARGS)

##@ Rust workspace
test: ## Run Rust workspace tests
	cargo test --workspace

coverage: ## Report Rust workspace test coverage (requires cargo-llvm-cov)
	cargo llvm-cov --workspace

fmt: ## Check Rust formatting
	cargo fmt --all -- --check
