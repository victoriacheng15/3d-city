# 3D City

3D City is an interactive 3D map of Vancouver that runs in the browser. Start near Queen Elizabeth Park, then orbit, pan, and zoom through the city. Building outlines come from the City of Vancouver, and buildings with heights from processed laser scans appear in 3D.

I built the data processor in Rust, the viewer in TypeScript and Three.js, and the static deployment workflow with GitHub Actions.

[Explore 3D City](https://victoriacheng15.github.io/3d-city/) · [Map data and attribution](#map-data)

![Rust](https://img.shields.io/badge/Rust-000000.svg?style=for-the-badge&logo=rust&logoColor=white)
![TypeScript](https://img.shields.io/badge/TypeScript-3178C6.svg?style=for-the-badge&logo=typescript&logoColor=white)
![Three.js](https://img.shields.io/badge/Three.js-000000.svg?style=for-the-badge&logo=threedotjs&logoColor=white)
![Vite](https://img.shields.io/badge/Vite-646CFF.svg?style=for-the-badge&logo=vite&logoColor=white)
![GitHub Actions](https://img.shields.io/badge/GitHub%20Actions-2088FF.svg?style=for-the-badge&logo=githubactions&logoColor=white)

## Roadmap

- [x] Show green spaces (January 1, 2027).
- [ ] Add roads and bridges.
- [ ] Add water and shoreline outlines.
- [ ] Extend LiDAR-based building heights across Vancouver.
- [ ] Add terrain elevation for hills and slopes.

## Why 3D City?

I built 3D City to learn how to turn map data into 3D models people can explore in a browser. I started with Vancouver because I know the city and can recognize the places I’m modelling.

## How It Works

The Rust processor projects building outlines onto a shared grid and uses ground and roof points from the laser scans to estimate heights. It exports flat outline chunks and 3D models in GLB format. Buildings without a processed height stay flat, so the city is still viewable while I work through more scans in batches.

The viewer uses manifests to find the files it needs as the camera moves. It prioritizes nearby visible tiles and batches their 3D geometry to reduce draw calls.

```mermaid
flowchart LR
    Footprints["Building outlines"] --> Processor["Rust processor"]
    LiDAR["Laser scans"] --> Processor
    Processor --> Assets["Outline chunks, GLBs, and manifests"]
    Assets --> Viewer["Three.js viewer"]
```

### Deployment to GitHub Pages

```mermaid
flowchart LR
    A["Push to main"] --> B["GitHub Actions"]
    B --> C["Build the viewer with Vite"]
    C --> D["Upload the site and map tiles"]
    D --> E["Deploy to GitHub Pages"]
```

## Local Development

You’ll need Git, Make, and Node.js 24. The repository includes generated assets, so you can run the viewer without downloading LiDAR.

```sh
git clone https://github.com/victoriacheng15/3d-city.git
cd 3d-city
make install
make dev
```

Open [localhost:5173](http://localhost:5173/) or run `make preview` to serve the production build. Run `make fmt test` for Rust checks.

To process another Vancouver batch, install Rust and Python 3.11 or newer and place the downloaded GeoJSON and ZIPs in `data/raw/`.

```sh
make process CITY=vancouver DRY_RUN=1
make process CITY=vancouver
make map-assets CITY=vancouver
```

## Map Data

| City | Year | Dataset |
| --- | --- | --- |
| Vancouver | 2015 | [Building footprints](https://opendata.vancouver.ca/explore/dataset/building-footprints-2015/) |
| | 2022 | [LiDAR](https://opendata.vancouver.ca/explore/assets/lidar-2022/) |

Contains information licensed under the [Open Government Licence – Vancouver](https://opendata.vancouver.ca/pages/licence/).
