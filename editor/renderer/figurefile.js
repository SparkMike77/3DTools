// The .figure file: a FigureBuilder figure, as the settings of 3DTools's figure maker ("figure")
// with its head scan inside (docs/figurebuilder/). Read the same way by FigureBuilder and 3DTools,
// so a figure is the same body in both.
export const MAKER = 'figure';
export const FORMAT = '3dtools-figure';
export const VERSION = 1;
export const BODIES = { male: 'Male', female: 'Female', mannequin: 'Mannequin', mannequin_female: 'Female mannequin' };

/** The text of a .figure file holding `params` (and the scan, and the person it was fitted to). */
export function figureText(params, scan = null, person = null) {
  const out = { format: FORMAT, version: VERSION, maker: MAKER, params };
  // the scan inside the file, so it opens anywhere (the maker's file path is this computer's)
  if (params.head_swap === 'scan' && scan) out.scan = { name: scan.name, obj: scan.obj };
  if (person) out.person = person;   // metres
  return JSON.stringify(out, null, 2);
}

/** A short hash of `text` (FNV-1a), naming the scan file it is written to. */
export function hashOf(text) {
  let h = 0x811c9dc5;
  for (let i = 0; i < text.length; i++) { h ^= text.charCodeAt(i); h = Math.imul(h, 0x01000193) >>> 0; }
  return h.toString(16).padStart(8, '0');
}

/** The scan `obj` written where the maker reads it (this program's data folder): its path. */
export async function scanFile(host, obj) {
  const dir = (await host.posesPath()).replace(/[\\/][^\\/]+$/, '');
  const path = `${dir}\\scan-${hashOf(obj)}.obj`;
  await host.writeText(path, obj);
  return path;
}

/** Read the .figure file `file`: { params (head_file set to the scan written out), scan, person },
 * or an error saying what is wrong with it. */
export async function readFigure(host, file) {
  const text = await host.readText(file);
  if (text == null) throw new Error(`Could not read ${file}`);
  let data;
  try { data = JSON.parse(text); } catch { throw new Error(`${file} is not a figure file`); }
  if (data?.format !== FORMAT || data.maker !== MAKER || typeof data.params !== 'object') throw new Error(`${file} is not a figure file`);
  if (data.version > VERSION) throw new Error(`${file} was made by a newer FigureBuilder`);
  if (!BODIES[data.params.body]) throw new Error(`${file} uses a body FigureBuilder doesn't offer (${data.params.body})`);
  if (data.params.head_swap === 'scan') {
    if (typeof data.scan?.obj !== 'string') throw new Error(`${file} has a head scan setting but no scan in it`);
    data.params.head_file = await scanFile(host, data.scan.obj);
  }
  return { params: data.params, scan: data.scan || null, person: data.person || null };
}
