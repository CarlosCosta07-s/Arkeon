use std::env;
use std::fs;
use std::path::PathBuf;

const ICON_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" role="img" aria-labelledby="title desc">
  <title id="title">Arkeon</title>
  <desc id="desc">Emblema vetorial original inspirado na forma e no tema dimensional de Giratina.</desc>
  <defs>
    <linearGradient id="void" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#29213f"/>
      <stop offset="0.55" stop-color="#10111e"/>
      <stop offset="1" stop-color="#05070d"/>
    </linearGradient>
    <linearGradient id="rift" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#f3d69a"/>
      <stop offset="0.45" stop-color="#b88b53"/>
      <stop offset="1" stop-color="#7650a1"/>
    </linearGradient>
    <linearGradient id="platinum" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#f0e9df"/>
      <stop offset="1" stop-color="#9da0b2"/>
    </linearGradient>
    <linearGradient id="shadow" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#542e75"/>
      <stop offset="1" stop-color="#170f2b"/>
    </linearGradient>
    <filter id="glow" x="-60%" y="-60%" width="220%" height="220%">
      <feGaussianBlur stdDeviation="8" result="blur"/>
      <feMerge><feMergeNode in="blur"/><feMergeNode in="SourceGraphic"/></feMerge>
    </filter>
  </defs>
  <rect x="14" y="14" width="484" height="484" rx="112" fill="url(#void)" stroke="#59456f" stroke-width="5"/>
  <circle cx="256" cy="250" r="176" fill="none" stroke="#191625" stroke-width="26"/>
  <circle cx="256" cy="250" r="176" fill="none" stroke="url(#rift)" stroke-width="5" stroke-dasharray="390 28 64 26" transform="rotate(-26 256 250)" opacity=".95"/>
  <path d="M256 56 C224 93 219 133 232 165 C198 151 166 159 145 183 C176 181 194 194 205 218 C170 218 141 242 127 270 C160 256 187 265 204 287 C169 304 149 335 151 368 C180 343 207 341 229 353 C209 384 215 414 238 445 C241 405 258 385 281 377 C293 412 318 432 351 438 C330 403 333 376 349 356 C377 373 408 369 435 347 C399 345 377 329 370 304 C405 297 429 273 439 241 C408 261 381 258 360 242 C379 213 378 181 359 153 C350 190 328 208 300 210 C306 171 291 113 256 56Z" fill="url(#shadow)" stroke="#8b65a9" stroke-width="7" stroke-linejoin="round"/>
  <path d="M255 111 C235 147 234 184 250 216 C226 205 205 210 188 229 C214 226 231 239 238 259 C220 284 218 311 232 334 C243 309 257 296 276 291 C283 322 302 342 327 350 C313 322 316 299 330 281 C351 285 370 276 384 256 C356 264 335 255 325 236 C341 216 343 190 331 167 C323 195 306 209 282 211 C288 174 275 139 255 111Z" fill="url(#platinum)" stroke="#f1d8ab" stroke-width="5" stroke-linejoin="round"/>
  <path d="M253 171 C241 202 248 231 266 249 C249 272 250 306 267 332 C283 302 287 275 276 249 C292 225 289 196 273 172Z" fill="#242033" stroke="#d6a75f" stroke-width="5"/>
  <path d="M244 224 L215 207 L224 243 L203 264 L238 263Z" fill="#8e263e"/>
  <path d="M278 224 L307 207 L298 243 L319 264 L284 263Z" fill="#8e263e"/>
  <path d="M239 271 Q256 281 273 271" fill="none" stroke="#8f314a" stroke-width="7" stroke-linecap="round"/>
  <path d="M124 151 L78 119 L102 181 L77 220 L138 205Z" fill="#282036" stroke="#b88b53" stroke-width="5" stroke-linejoin="round"/>
  <path d="M388 151 L434 119 L410 181 L435 220 L374 205Z" fill="#282036" stroke="#b88b53" stroke-width="5" stroke-linejoin="round"/>
  <path d="M128 326 L77 352 L129 369 L144 414 L173 366Z" fill="#282036" stroke="#b88b53" stroke-width="5" stroke-linejoin="round"/>
  <path d="M384 326 L435 352 L383 369 L368 414 L339 366Z" fill="#282036" stroke="#b88b53" stroke-width="5" stroke-linejoin="round"/>
  <path d="M256 68 L241 105 L256 133 L271 105Z" fill="#d8b16e" filter="url(#glow)"/>
  <circle cx="238" cy="237" r="5" fill="#d94c61"/>
  <circle cx="274" cy="237" r="5" fill="#d94c61"/>
  <path d="M179 454 Q256 474 333 454" fill="none" stroke="#a58bbd" stroke-width="4" stroke-linecap="round" opacity=".8"/>
</svg>
"##;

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
