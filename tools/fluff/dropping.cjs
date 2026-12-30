// A small asymmetrical chalk-and-olive splash. Both clients use the full
// canvas at 38 × 11 logical points, anchored at the bottom edge.
const fs = require('node:fs/promises');
const path = require('node:path');
const sharp = require('sharp');

module.exports = async function dropping() {
  const root = path.resolve(__dirname, '../..');
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 304 88" width="608" height="176">
  <defs>
   <linearGradient id="rim" x1="0" y1="0" x2=".06" y2="1">
    <stop stop-color="#fffef4"/><stop offset=".63" stop-color="#f9f3dc"/><stop offset="1" stop-color="#dfd7bb"/>
   </linearGradient>
   <linearGradient id="olive" x1=".22" y1="0" x2=".54" y2=".96">
    <stop stop-color="#8a8561"/><stop offset=".5" stop-color="#756f52"/><stop offset="1" stop-color="#514d3d"/>
   </linearGradient>
  </defs>
  <g stroke-linejoin="round" stroke-linecap="round">
   <path d="M36 71 Q42 59 122 60 C204 53 265 68 266 77 C265 83 223 83 169 87 Q57 88 36 71Z" fill="#303d39" opacity=".21"/>
   <path d="M52 62 C38 58 18 59 17 50 C16 44 27 43 42 44 Q67 45 81 38
   C98 29 105 27 112 18 C123 6 140 6 158 16 Q173 22 189 21
   C214 16 214 37 234 40 Q280 45 284 54 Q286 60 261 60
   C239 60 262 68 254 72 Q248 76 210 74
   C189 74 193 84 173 84 Q153 85 146 81 C115 69 119 83 97 80 Q88 79 80 73
   C67 66 47 76 40 69 Q37 65 52 62Z" fill="url(#rim)" stroke="#666352" stroke-width="3.8"/>
   <path d="M71 58 Q82 42 112 33 Q151 20 198 38 Q212 40 228 54
   Q233 65 211 65 Q169 62 160 71 Q147 75 130 70 Q108 62 96 67 Q76 70 71 58" fill="#c3b99c" opacity=".66"/>
   <path d="M72 53 Q75 47 93 41 Q108 37 112 24 C118 7 130 2 146 4
   C162 5 164 17 175 18 Q199 15 205 34 C210 43 206 47 221 51
   Q227 58 211 59 Q183 57 168 64 Q151 71 135 63
   Q124 57 109 60 C93 65 68 62 72 53Z" fill="url(#olive)" stroke="#514c40" stroke-width="3.4"/>
   <path d="M82 51 Q109 46 116 31 Q123 10 142 11 Q150 12 154 17
   Q137 14 126 32 C115 49 96 49 82 51" fill="#b9b492" opacity=".69"/>
   <path d="M146 31 Q157 21 174 23 Q183 22 191 28 Q182 26 176 29 Q162 27 146 36Z" fill="#aaa381" opacity=".64"/>
   <path d="M176 43 Q191 41 202 50 Q188 49 172 56 Q150 65 137 54 Q161 57 176 43" fill="#4d4b3d" opacity=".73"/>
   <path d="M57 51 Q72 50 82 45 M211 36 Q218 46 236 48 M105 73 Q125 67 144 75" fill="none" stroke="#fffef4" stroke-width="5"/>
   <path d="M4 31 Q1 22 10 21 Q20 22 25 31 Q26 36 18 36 Q9 37 4 31 M285 70 Q297 63 301 70 Q303 76 294 77 Q282 78 285 70" fill="url(#rim)" stroke="#77715b" stroke-width="3.4"/>
  </g></svg>`;
  const png = await sharp(Buffer.from(svg)).resize(304, 88).png().toBuffer();
  for (const folder of ['Resources','windows/public']) {
    const dest = path.join(root,folder,'Sprites/fluff');
    await fs.mkdir(dest, {recursive:true});
    await fs.writeFile(path.join(dest,'poop.png'),png);
  }
};
if (require.main === module) module.exports().catch(err => { console.error(err); process.exitCode = 1; });
