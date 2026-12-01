//! Ferramenta para gerar o emblema vetorial do Arkeon a partir de SVG escrito em código.

use std::env;
use std::fs;
use std::path::PathBuf;

// SVG vetorial desenhado em código: não depende de PNG, JPEG ou arte gerada.
const ICON_SVG: &str = r###"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" role="img" aria-labelledby="title description">
  <title id="title">Arkeon</title>
  <desc id="description">Emblema original do Arkeon: um monograma A dourado em lâminas, sobre um portal sombrio com tentáculos de sombra, em carmesim, preto e dourado.</desc>
  <defs>
    <clipPath id="tile"><rect x="0" y="0" width="512" height="512" rx="112"/></clipPath>
    <radialGradient id="bg" cx="256" cy="230" r="360" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#a3142f"/>
      <stop offset="0.5" stop-color="#6e0b1f"/>
      <stop offset="1" stop-color="#2a0410"/>
    </radialGradient>
    <radialGradient id="void" cx="256" cy="256" r="120" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#000000"/>
      <stop offset="0.7" stop-color="#12030a"/>
      <stop offset="1" stop-color="#3a0612"/>
    </radialGradient>
    <linearGradient id="gold" x1="180" y1="70" x2="330" y2="420" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#fff3cc"/>
      <stop offset="0.35" stop-color="#f0c56a"/>
      <stop offset="0.75" stop-color="#c4862e"/>
      <stop offset="1" stop-color="#7d4d16"/>
    </linearGradient>
    <linearGradient id="shadow" x1="0" y1="160" x2="0" y2="20" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#050106"/>
      <stop offset="1" stop-color="#1c0a1e"/>
    </linearGradient>
    <filter id="glow" x="-50%" y="-50%" width="200%" height="200%">
      <feGaussianBlur stdDeviation="7" result="b"/>
      <feMerge><feMergeNode in="b"/><feMergeNode in="SourceGraphic"/></feMerge>
    </filter>
    <filter id="softglow" x="-50%" y="-50%" width="200%" height="200%">
      <feGaussianBlur stdDeviation="14"/>
    </filter>
    <!-- tentáculo de sombra (apontando para cima, rotacionado em volta do centro) -->
    <path id="tendril" d="M234,158 C222,118 246,92 284,80 C316,70 336,56 332,30 C352,60 334,94 302,108 C274,120 270,138 278,158 Z"/>
    <!-- monograma A em lâminas -->
    <path id="mono" fill-rule="evenodd" d="
      M256,64 L364,414 L306,414 L284,346 L228,346 L206,414 L148,414 Z
      M256,184 L278,302 L234,302 Z"/>
    <path id="bladeL" d="M236,320 Q168,306 92,226 Q132,318 212,374 Z"/>
    <path id="bladeR" d="M276,320 Q344,306 420,226 Q380,318 300,374 Z"/>
  </defs>

  <g clip-path="url(#tile)">
    <rect width="512" height="512" fill="url(#bg)"/>

    <!-- brilho atrás do portal -->
    <circle cx="256" cy="256" r="130" fill="#ff2a3c" opacity="0.45" filter="url(#softglow)"/>

    <!-- tentáculos -->
    <g fill="url(#shadow)" stroke="#000" stroke-width="3" stroke-linejoin="round">
      <use href="#tendril" transform="rotate(0 256 256)"/>
      <use href="#tendril" transform="rotate(60 256 256)"/>
      <use href="#tendril" transform="rotate(120 256 256)"/>
      <use href="#tendril" transform="rotate(180 256 256)"/>
      <use href="#tendril" transform="rotate(240 256 256)"/>
      <use href="#tendril" transform="rotate(300 256 256)"/>
    </g>
    <!-- brasas nas pontas -->
    <g fill="#ff4a3d" filter="url(#glow)">
      <circle cx="332" cy="34" r="5" transform="rotate(0 256 256)"/>
      <circle cx="332" cy="34" r="5" transform="rotate(60 256 256)"/>
      <circle cx="332" cy="34" r="5" transform="rotate(120 256 256)"/>
      <circle cx="332" cy="34" r="5" transform="rotate(180 256 256)"/>
      <circle cx="332" cy="34" r="5" transform="rotate(240 256 256)"/>
      <circle cx="332" cy="34" r="5" transform="rotate(300 256 256)"/>
    </g>

    <!-- portal -->
    <circle cx="256" cy="256" r="116" fill="url(#void)"/>
    <circle cx="256" cy="256" r="116" fill="none" stroke="#ff3b3b" stroke-width="5" filter="url(#glow)"/>
    <circle cx="256" cy="256" r="96" fill="none" stroke="#ff3b3b" stroke-width="1.5" stroke-dasharray="4 10" opacity="0.6"/>

    <!-- aberração cromática -->
    <g opacity="0.55">
      <g fill="#ff2040" transform="translate(-5 0)"><use href="#mono"/><use href="#bladeL"/><use href="#bladeR"/></g>
      <g fill="#2a50ff" transform="translate(5 0)"><use href="#mono"/><use href="#bladeL"/><use href="#bladeR"/></g>
    </g>

    <!-- monograma -->
    <g fill="url(#gold)" stroke="#140306" stroke-width="7" stroke-linejoin="miter" paint-order="stroke">
      <use href="#bladeL"/>
      <use href="#bladeR"/>
      <use href="#mono"/>
    </g>
    <!-- faixa de luz no monograma -->
    <path d="M256,64 L268,104 L236,346 L228,346 Z" fill="#fffbe8" opacity="0.35"/>

    <!-- núcleo -->
    <path d="M256,214 L268,256 L256,290 L244,256 Z" fill="#ff4a3d" filter="url(#glow)"/>
    <path d="M256,226 L262,256 L256,276 L250,256 Z" fill="#ffd2c4"/>
  </g>
</svg>"###;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output = env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("assets/branding/arkeon.svg"));

    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?;
    }

    fs::write(&output, ICON_SVG)?;
    println!("Ícone vetorial gerado em {}", output.display());
    Ok(())
}
