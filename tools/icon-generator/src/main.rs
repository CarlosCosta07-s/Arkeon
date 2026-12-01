use std::env;
use std::fs;
use std::path::PathBuf;

// SVG vetorial desenhado em código: não depende de PNG, JPEG ou arte gerada.
const ICON_SVG: &str = r###"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" role="img" aria-labelledby="title description">
  <title id="title">Arkeon</title>
  <desc id="description">Emblema vetorial original do Arkeon, com uma silhueta radial inspirada em Giratina, em roxo, platina e dourado.</desc>
  <defs>
    <linearGradient id="background" x1="44" y1="26" x2="462" y2="492" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#1d172d"/>
      <stop offset="0.58" stop-color="#11101d"/>
      <stop offset="1" stop-color="#090b14"/>
    </linearGradient>
    <linearGradient id="wing" x1="110" y1="110" x2="405" y2="412" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#674b87"/>
      <stop offset="0.48" stop-color="#38264f"/>
      <stop offset="1" stop-color="#21172f"/>
    </linearGradient>
    <linearGradient id="wingEdge" x1="116" y1="108" x2="398" y2="416" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#b58cc8"/>
      <stop offset="0.52" stop-color="#80619f"/>
      <stop offset="1" stop-color="#533b70"/>
    </linearGradient>
    <linearGradient id="platinum" x1="225" y1="78" x2="291" y2="333" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#fff5d9"/>
      <stop offset="0.45" stop-color="#e9dfd1"/>
      <stop offset="1" stop-color="#9e9aac"/>
    </linearGradient>
    <linearGradient id="gold" x1="201" y1="55" x2="316" y2="385" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#f8dfa0"/>
      <stop offset="0.52" stop-color="#c19a57"/>
      <stop offset="1" stop-color="#80613c"/>
    </linearGradient>
    <linearGradient id="core" x1="242" y1="139" x2="273" y2="310" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#171522"/>
      <stop offset="0.58" stop-color="#090b13"/>
      <stop offset="1" stop-color="#30233c"/>
    </linearGradient>
    <linearGradient id="crimson" x1="216" y1="190" x2="296" y2="271" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#e65b67"/>
      <stop offset="1" stop-color="#8b263f"/>
    </linearGradient>
    <filter id="softGlow" x="-50%" y="-50%" width="200%" height="200%">
      <feGaussianBlur stdDeviation="5" result="blur"/>
      <feMerge><feMergeNode in="blur"/><feMergeNode in="SourceGraphic"/></feMerge>
    </filter>
  </defs>

  <!-- Fundo e moldura do aplicativo -->
  <rect x="17" y="17" width="478" height="478" rx="101" fill="url(#background)" stroke="#59466e" stroke-width="4"/>
  <rect x="27" y="27" width="458" height="458" rx="91" fill="none" stroke="#211b30" stroke-width="2"/>

  <!-- Anel dimensional interrompido -->
  <circle cx="256" cy="251" r="174" fill="none" stroke="#41334e" stroke-width="2" opacity=".7"/>
  <circle cx="256" cy="251" r="174" fill="none" stroke="url(#gold)" stroke-width="4" stroke-linecap="round" stroke-dasharray="184 24 68 18 126 120" transform="rotate(-91 256 251)" opacity=".9"/>

  <!-- Seis extensões da silhueta, desenhadas como formas vetoriais -->
  <g fill="url(#wing)" stroke="url(#wingEdge)" stroke-width="6" stroke-linejoin="round" stroke-linecap="round">
    <path d="M239 184 C217 147 182 123 146 132 C160 146 166 163 164 180 L98 112 L116 190 L96 229 C128 215 158 222 185 251 C198 224 217 200 239 184Z"/>
    <path d="M273 184 C295 147 330 123 366 132 C352 146 346 163 348 180 L414 112 L396 190 L416 229 C384 215 354 222 327 251 C314 224 295 200 273 184Z"/>
    <path d="M211 267 C181 276 151 302 143 336 L108 360 L157 378 L185 414 L207 360 C228 339 240 310 236 282Z"/>
    <path d="M301 267 C331 276 361 302 369 336 L404 360 L355 378 L327 414 L305 360 C284 339 272 310 276 282Z"/>
    <path d="M240 279 C218 315 222 367 256 431 C290 367 294 315 272 279 C266 292 246 292 240 279Z"/>
  </g>

  <!-- Pontas douradas laterais -->
  <g fill="#261e34" stroke="url(#gold)" stroke-width="5" stroke-linejoin="round">
    <path d="M116 158 L77 126 L95 194 L78 220 L132 204Z"/>
    <path d="M396 158 L435 126 L417 194 L434 220 L380 204Z"/>
    <path d="M151 335 L107 361 L150 379 L163 407 L184 365Z"/>
    <path d="M361 335 L405 361 L362 379 L349 407 L328 365Z"/>
  </g>

  <!-- Corpo central em platina -->
  <path d="M256 76 C237 101 229 128 239 153 C221 171 218 202 234 226 C218 251 224 284 247 309 L256 335 L265 309 C288 284 294 251 278 226 C294 202 291 171 273 153 C283 128 275 101 256 76Z" fill="url(#platinum)" stroke="url(#gold)" stroke-width="5" stroke-linejoin="round"/>

  <!-- Crista superior e lâmina central -->
  <path d="M256 39 L235 79 L256 124 L277 79Z" fill="url(#wing)" stroke="url(#gold)" stroke-width="5" stroke-linejoin="round"/>
  <path d="M256 56 L245 80 L256 103 L267 80Z" fill="#e9c77f"/>
  <path d="M256 121 C239 150 239 185 256 211 C273 185 273 150 256 121Z" fill="url(#core)" stroke="#b89a64" stroke-width="3"/>
  <path d="M256 205 C238 228 239 274 256 309 C273 274 274 228 256 205Z" fill="url(#core)" stroke="#b89a64" stroke-width="3"/>

  <!-- Marcas vermelhas no peito -->
  <g fill="url(#crimson)" stroke="#6e263f" stroke-width="2" stroke-linejoin="round">
    <path d="M236 193 L210 184 L224 211 L244 216Z"/>
    <path d="M276 193 L302 184 L288 211 L268 216Z"/>
    <path d="M256 215 L244 235 L256 251 L268 235Z"/>
  </g>

  <!-- Filetes dourados que percorrem o núcleo -->
  <g fill="none" stroke="url(#gold)" stroke-width="4" stroke-linecap="round" stroke-linejoin="round">
    <path d="M246 139 C235 171 238 196 251 218"/>
    <path d="M266 139 C277 171 274 196 261 218"/>
    <path d="M251 250 C240 274 245 294 256 313 C267 294 272 274 261 250"/>
  </g>

  <!-- Olhos e pontos de energia -->
  <g fill="#f0cf86" filter="url(#softGlow)">
    <circle cx="244" cy="225" r="4"/>
    <circle cx="268" cy="225" r="4"/>
  </g>
  <path d="M226 349 Q256 365 286 349" fill="none" stroke="#b89a64" stroke-width="3" stroke-linecap="round" opacity=".9"/>
  <path d="M181 455 Q256 474 331 455" fill="none" stroke="#8b719f" stroke-width="3" stroke-linecap="round" opacity=".8"/>
</svg>
"###;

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
