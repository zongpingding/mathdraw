// Inspect the decoded drawing operations of local MDVA samples.
const fs = require("node:fs");
const path = require("node:path");
const { MdvaDocument } = require("../../crates/mathdraw-export/src/html_anim/player.js");

function identical(a, b) {
  return b !== undefined && a.length === b.length && a.every((v, i) => Object.is(v, b[i]));
}

function samePoints(a, b) {
  return b && identical(a.xs, b.xs) && identical(a.ys, b.ys);
}

function duplicates(points) {
  const seen = new Set();
  for (let i = 0; i < points.xs.length; i++) seen.add(points.xs[i] + "," + points.ys[i]);
  return points.xs.length - seen.size;
}

function countColours(op, stats) {
  const flat = op.op === 0x10;
  const stride = flat ? op.tCnt : op.vCnt;
  const c = op.colBytes;
  const colour = i => c[i] | (c[i + stride] << 8) | (c[i + 2*stride] << 16) | (c[i + 3*stride] << 24);
  let previous = null;
  let length = 0;
  for (let t = 0; t < op.tCnt; t++) {
    const key = colour(flat ? t : op.indices[t * 3]);
    const uniform = flat || (colour(op.indices[t*3+1]) === key && colour(op.indices[t*3+2]) === key);
    if (!uniform || (key >>> 24) !== 255) {
      previous = null;
      continue;
    }
    stats.opaqueConstant++;
    length = previous === key ? length + 1 : 1;
    if (length >= 2) stats.constantInRuns += length === 2 ? 2 : 1;
    previous = key;
  }
}

function countMesh(op, prior, stats) {
  stats.meshBatches++;
  stats.triangles += op.tCnt;
  stats.vertices += op.vCnt;
  stats.repeatedPositions += duplicates(op.verts);
  countColours(op, stats);
  if (!prior || !identical(op.indices, prior.indices)) return;
  stats.sameIndices++;
  if (samePoints(op.verts, prior.verts)) stats.sameGeometry++;
}

function countOperation(op, prior, stats) {
  if (op.verts) return countMesh(op, prior, stats);
  if (op.path) {
    stats.paths++;
    if (!prior || !identical(op.path.cmds, prior.path.cmds)) return;
    stats.sameCommands++;
    if (samePoints(op.path, prior.path)) stats.samePaths++;
  } else if (op.op === 0x22) {
    stats.lineBatches++;
    stats.linePoints += op.xs.length;
    stats.repeatedLinePoints += duplicates(op);
    if (samePoints(op, prior) && identical(op.counts, prior.counts)) stats.sameLines++;
  }
}

async function profile(file) {
  const data = fs.readFileSync(file);
  const doc = new MdvaDocument(data);
  const stats = {
    file: path.basename(file), bytes: data.length, frames: doc.footer.frameCount,
    caps: doc.header.reqCaps, meshBatches: 0, triangles: 0, vertices: 0, repeatedPositions: 0,
    opaqueConstant: 0, constantInRuns: 0, sameIndices: 0, sameGeometry: 0,
    paths: 0, sameCommands: 0, samePaths: 0, lineBatches: 0, linePoints: 0,
    repeatedLinePoints: 0, sameLines: 0, sameRawLengthAsAnchor: 0,
  };
  let prev = [];
  for (let k = 0; k < stats.frames; k++) {
    const { ops } = await doc.decodeFrame(k);
    const anchor = k - k % 15;
    if (anchor !== k && doc.index[k].rawLen === doc.index[anchor].rawLen) stats.sameRawLengthAsAnchor++;
    ops.forEach((op, i) => countOperation(op, prev[i]?.op === op.op ? prev[i] : undefined, stats));
    prev = ops;
  }
  return stats;
}

async function main() {
  const results = [];
  for (const file of process.argv.slice(2)) results.push(await profile(file));
  console.log(JSON.stringify(results, null, 2));
}

main().catch(error => { console.error(error); process.exitCode = 1; });
