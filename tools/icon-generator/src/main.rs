//! Ferramenta para gerar o emblema vetorial do Arkeon a partir de SVG escrito em código.

use std::env;
use std::fs;
use std::path::PathBuf;

// SVG vetorial desenhado em código: não depende de PNG, JPEG ou arte gerada.
const ICON_SVG: &str = r###"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" role="img" aria-labelledby="title description">
  <title id="title">Arkeon</title>
  <desc id="description">Emblema original do Arkeon: uma esfera cósmica em três espirais, azul para o tempo, rosa para o espaço e dourado-carmesim para a distorção, ao redor de uma estrela de criação.</desc>
  <defs>
    <radialGradient id="sky" cx="256" cy="256" r="340" gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="#2b2560"/><stop offset="0.6" stop-color="#120f2e"/><stop offset="1" stop-color="#06050f"/></radialGradient>
    <radialGradient id="time" cx="256" cy="256" r="176" gradientUnits="userSpaceOnUse"><stop offset="0.08" stop-color="#d5f1ff"/><stop offset="0.55" stop-color="#4d8fd6"/><stop offset="1" stop-color="#17346e"/></radialGradient>
    <radialGradient id="space" cx="256" cy="256" r="176" gradientUnits="userSpaceOnUse"><stop offset="0.08" stop-color="#ffe6f4"/><stop offset="0.55" stop-color="#cf77b8"/><stop offset="1" stop-color="#5a2370"/></radialGradient>
    <radialGradient id="warp" cx="256" cy="256" r="176" gradientUnits="userSpaceOnUse"><stop offset="0.08" stop-color="#ffe3a1"/><stop offset="0.55" stop-color="#b0432f"/><stop offset="1" stop-color="#2a0d17"/></radialGradient>
    <radialGradient id="shine" cx="196" cy="168" r="230" gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="#ffffff" stop-opacity="0.32"/><stop offset="0.5" stop-color="#ffffff" stop-opacity="0"/><stop offset="1" stop-color="#000000" stop-opacity="0.3"/></radialGradient>
    <filter id="blur" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="13"/></filter>
  </defs>
  <rect width="512" height="512" rx="112" fill="url(#sky)"/>
  <g fill="#ffffff">
    <circle cx="78" cy="96" r="2.5" opacity="0.75"/>
    <circle cx="432" cy="74" r="3" opacity="0.75"/>
    <circle cx="458" cy="300" r="2" opacity="0.75"/>
    <circle cx="60" cy="356" r="2" opacity="0.75"/>
    <circle cx="120" cy="444" r="3" opacity="0.75"/>
    <circle cx="398" cy="438" r="2.5" opacity="0.75"/>
    <circle cx="256" cy="34" r="2" opacity="0.75"/>
    <circle cx="40" cy="220" r="1.5" opacity="0.75"/>
    <circle cx="478" cy="170" r="1.5" opacity="0.75"/>
  </g>
  <circle cx="256" cy="256" r="176" fill="#7a6cff" opacity="0.55" filter="url(#blur)"/>
  <path fill="url(#time)" d="M256.0,256.0 L256.5,248.7 L258.1,241.5 L260.8,234.5 L264.4,227.9 L269.0,221.7 L274.6,216.1 L281.0,211.2 L288.2,207.0 L296.2,203.6 L304.8,201.2 L313.9,199.8 L323.4,199.4 L333.3,200.2 L343.4,202.1 L353.6,205.2 L363.7,209.5 L373.8,215.1 L383.5,221.8 L392.9,229.8 L401.7,239.0 L409.9,249.3 L417.3,260.7 L423.8,273.1 L429.3,286.6 A176,176 0 0 1 142.9,390.8 L157.3,392.7 L171.3,393.3 L184.9,392.6 L197.9,390.7 L210.3,387.6 L221.8,383.5 L232.6,378.4 L242.4,372.5 L251.2,365.9 L259.0,358.6 L265.7,350.8 L271.3,342.7 L275.7,334.2 L279.1,325.6 L281.3,317.0 L282.3,308.4 L282.3,300.1 L281.2,292.0 L279.2,284.4 L276.1,277.3 L272.2,270.9 L267.5,265.1 L262.1,260.1 L256.0,256.0 Z"/>
  <path fill="url(#space)" d="M256.0,256.0 L262.1,260.1 L267.5,265.1 L272.2,270.9 L276.1,277.3 L279.2,284.4 L281.2,292.0 L282.3,300.1 L282.3,308.4 L281.3,317.0 L279.1,325.6 L275.7,334.2 L271.3,342.7 L265.7,350.8 L259.0,358.6 L251.2,365.9 L242.4,372.5 L232.6,378.4 L221.8,383.5 L210.3,387.6 L197.9,390.7 L184.9,392.6 L171.3,393.3 L157.3,392.7 L142.9,390.8 A176,176 0 0 1 195.8,90.6 L186.9,102.1 L179.4,114.0 L173.3,126.1 L168.4,138.4 L164.9,150.6 L162.7,162.7 L161.7,174.5 L161.9,185.9 L163.2,196.9 L165.6,207.3 L169.0,217.0 L173.3,225.9 L178.4,234.0 L184.2,241.2 L190.6,247.4 L197.4,252.6 L204.7,256.7 L212.2,259.8 L219.8,261.8 L227.5,262.8 L235.0,262.6 L242.4,261.4 L249.4,259.2 L256.0,256.0 Z"/>
  <path fill="url(#warp)" d="M256.0,256.0 L249.4,259.2 L242.4,261.4 L235.0,262.6 L227.5,262.8 L219.8,261.8 L212.2,259.8 L204.7,256.7 L197.4,252.6 L190.6,247.4 L184.2,241.2 L178.4,234.0 L173.3,225.9 L169.0,217.0 L165.6,207.3 L163.2,196.9 L161.9,185.9 L161.7,174.5 L162.7,162.7 L164.9,150.6 L168.4,138.4 L173.3,126.1 L179.4,114.0 L186.9,102.1 L195.8,90.6 A176,176 0 0 1 429.3,286.6 L423.8,273.1 L417.3,260.7 L409.9,249.3 L401.7,239.0 L392.9,229.8 L383.5,221.8 L373.8,215.1 L363.7,209.5 L353.6,205.2 L343.4,202.1 L333.3,200.2 L323.4,199.4 L313.9,199.8 L304.8,201.2 L296.2,203.6 L288.2,207.0 L281.0,211.2 L274.6,216.1 L269.0,221.7 L264.4,227.9 L260.8,234.5 L258.1,241.5 L256.5,248.7 L256.0,256.0 Z"/>
  <!-- tempo: marcas de relógio; espaço: órbitas; distorção: rastros quebrados -->
  <g fill="none" stroke-linecap="round" stroke-linejoin="round">
    <path stroke="#eaf8ff" stroke-width="9" stroke-dasharray="3 19" opacity="0.8" d="M317.7,261.6 L322.2,265.3 L326.5,269.4 L330.6,274.0 L334.3,279.0 L337.7,284.4 L340.8,290.1 L343.5,296.3 L345.8,302.7 L347.6,309.5 L349.0,316.6 L349.9,323.9 L350.4,331.4 L350.3,339.2 L349.6,347.1 L348.4,355.1 L346.7,363.2 L344.3,371.4 L341.4,379.5 L337.9,387.7 L333.8,395.8"/>
    <path stroke="#fff0f8" stroke-width="3" opacity="0.75" d="M242.3,308.2 L238.1,312.4 L233.4,316.3 L228.2,319.8 L222.6,322.9 L216.7,325.7 L210.3,327.9 L203.7,329.7 L196.7,331.0 L189.5,331.8 L182.1,332.0 L174.4,331.6 L166.7,330.6 L158.8,329.0 L150.8,326.8 L142.9,324.0 L134.9,320.5 L127.0,316.4 L119.3,311.6 L111.7,306.2 L104.3,300.2"/>
    <path stroke="#fff0f8" stroke-width="2" opacity="0.5" d="M216.7,293.0 L210.9,294.3 L204.8,295.1 L198.6,295.4 L192.2,295.1 L185.7,294.2 L179.2,292.8 L172.6,290.8 L166.0,288.2 L159.5,285.0 L153.0,281.2 L146.8,276.9 L140.7,271.9 L134.8,266.4 L129.3,260.3 L124.0,253.7 L119.1,246.5 L114.6,238.9 L110.6,230.7 L107.0,222.1 L103.9,213.1"/>
    <circle cx="144.6" cy="300.6" r="11" fill="#fff0f8" stroke="none"/>
    <path stroke="#ffd36b" stroke-width="7" stroke-dasharray="38 16 18 16" d="M230.3,197.4 L231.4,191.8 L233.0,186.3 L235.0,180.8 L237.4,175.3 L240.4,169.9 L243.8,164.6 L247.7,159.5 L252.0,154.5 L256.7,149.7 L261.9,145.2 L267.6,140.9 L273.6,136.9 L280.0,133.2 L286.9,129.9 L294.0,127.0 L301.5,124.5 L309.3,122.4 L317.5,120.7 L325.8,119.5 L334.5,118.9"/>
    <path fill="#ffd36b" stroke="none" d="M204.6,189.0 L193.6,165.5 L219.5,167.8 Z M351.6,162.7 L332.6,161.0 L343.6,145.4 Z M260.0,106.0 L271.9,103.9 L267.8,115.3 Z"/>
  </g>
  <g fill="none" stroke="#0b0920" stroke-width="10" stroke-linecap="round">
    <path d="M256.0,256.0 L256.5,248.7 L258.1,241.5 L260.8,234.5 L264.4,227.9 L269.0,221.7 L274.6,216.1 L281.0,211.2 L288.2,207.0 L296.2,203.6 L304.8,201.2 L313.9,199.8 L323.4,199.4 L333.3,200.2 L343.4,202.1 L353.6,205.2 L363.7,209.5 L373.8,215.1 L383.5,221.8 L392.9,229.8 L401.7,239.0 L409.9,249.3 L417.3,260.7 L423.8,273.1 L429.3,286.6"/>
    <path d="M256.0,256.0 L262.1,260.1 L267.5,265.1 L272.2,270.9 L276.1,277.3 L279.2,284.4 L281.2,292.0 L282.3,300.1 L282.3,308.4 L281.3,317.0 L279.1,325.6 L275.7,334.2 L271.3,342.7 L265.7,350.8 L259.0,358.6 L251.2,365.9 L242.4,372.5 L232.6,378.4 L221.8,383.5 L210.3,387.6 L197.9,390.7 L184.9,392.6 L171.3,393.3 L157.3,392.7 L142.9,390.8"/>
    <path d="M256.0,256.0 L249.4,259.2 L242.4,261.4 L235.0,262.6 L227.5,262.8 L219.8,261.8 L212.2,259.8 L204.7,256.7 L197.4,252.6 L190.6,247.4 L184.2,241.2 L178.4,234.0 L173.3,225.9 L169.0,217.0 L165.6,207.3 L163.2,196.9 L161.9,185.9 L161.7,174.5 L162.7,162.7 L164.9,150.6 L168.4,138.4 L173.3,126.1 L179.4,114.0 L186.9,102.1 L195.8,90.6"/>
  </g>
  <circle cx="256" cy="256" r="176" fill="url(#shine)"/>
  <circle cx="256" cy="256" r="179" fill="none" stroke="#e9ddb0" stroke-width="7"/>
  <!-- estrela de criação -->
  <path fill="#ffe9a8" opacity="0.8" filter="url(#blur)" d="M256,190 L274,238 L322,256 L274,274 L256,322 L238,274 L190,256 L238,238 Z"/>
  <path fill="#fffdf2" stroke="#0b0920" stroke-width="6" paint-order="stroke" d="M256,196 Q264,248 316,256 Q264,264 256,316 Q248,264 196,256 Q248,248 256,196 Z"/>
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
