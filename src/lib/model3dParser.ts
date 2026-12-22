export interface Parsed3DMesh {
  format: 'obj' | 'stl' | 'u3d' | 'unknown';
  positions: Float32Array;
  normals: Float32Array;
  vertexCount: number;
  triangleCount: number;
}

function pushTriangleWithNormal(
  outPos: number[],
  outNorm: number[],
  ax: number,
  ay: number,
  az: number,
  bx: number,
  by: number,
  bz: number,
  cx: number,
  cy: number,
  cz: number,
  overrideNormal?: [number, number, number],
): void {
  outPos.push(ax, ay, az, bx, by, bz, cx, cy, cz);

  let nx = overrideNormal ? overrideNormal[0] : (by - ay) * (cz - az) - (bz - az) * (cy - ay);
  let ny = overrideNormal ? overrideNormal[1] : (bz - az) * (cx - ax) - (bx - ax) * (cz - az);
  let nz = overrideNormal ? overrideNormal[2] : (bx - ax) * (cy - ay) - (by - ay) * (cx - ax);

  const len = Math.hypot(nx, ny, nz);
  if (len > 1e-8) {
    nx /= len;
    ny /= len;
    nz /= len;
  } else {
    nx = 0;
    ny = 0;
    nz = 1;
  }
  outNorm.push(nx, ny, nz, nx, ny, nz, nx, ny, nz);
}

export function parseObjMesh(text: string): Parsed3DMesh {
  const verts: number[] = [];
  const positions: number[] = [];
  const normals: number[] = [];

  for (const rawLine of text.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith('#')) continue;
    const parts = line.split(/\s+/);
    if (parts[0] === 'v' && parts.length >= 4) {
      const x = Number.parseFloat(parts[1]);
      const y = Number.parseFloat(parts[2]);
      const z = Number.parseFloat(parts[3]);
      if (Number.isFinite(x) && Number.isFinite(y) && Number.isFinite(z)) {
        verts.push(x, y, z);
      }
    } else if (parts[0] === 'f' && parts.length >= 4) {
      const vertCount = Math.floor(verts.length / 3);
      const faceIndices: number[] = [];
      for (let i = 1; i < parts.length; i++) {
        const token = parts[i].split('/')[0];
        const idxRaw = Number.parseInt(token, 10);
        if (!Number.isFinite(idxRaw) || idxRaw === 0) continue;
        const resolved = idxRaw > 0 ? idxRaw - 1 : vertCount + idxRaw;
        if (resolved >= 0 && resolved < vertCount) {
          faceIndices.push(resolved);
        }
      }
      if (faceIndices.length >= 3) {
        const i0 = faceIndices[0] * 3;
        for (let k = 1; k + 1 < faceIndices.length; k++) {
          const i1 = faceIndices[k] * 3;
          const i2 = faceIndices[k + 1] * 3;
          pushTriangleWithNormal(
            positions,
            normals,
            verts[i0],
            verts[i0 + 1],
            verts[i0 + 2],
            verts[i1],
            verts[i1 + 1],
            verts[i1 + 2],
            verts[i2],
            verts[i2 + 1],
            verts[i2 + 2],
          );
        }
      }
    }
  }

  const posArr = new Float32Array(positions);
  const normArr = new Float32Array(normals);
  const vertexCount = Math.floor(posArr.length / 3);
  return {
    format: 'obj',
    positions: posArr,
    normals: normArr,
    vertexCount,
    triangleCount: Math.floor(vertexCount / 3),
  };
}

export function parseStlMesh(bytes: Uint8Array): Parsed3DMesh {
  if (bytes.byteLength >= 84) {
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    const triCount = view.getUint32(80, true);
    if (triCount > 0 && 84 + triCount * 50 === bytes.byteLength) {
      const positions = new Float32Array(triCount * 9);
      const normals = new Float32Array(triCount * 9);
      for (let i = 0; i < triCount; i++) {
        const off = 84 + i * 50;
        const nx = view.getFloat32(off, true);
        const ny = view.getFloat32(off + 4, true);
        const nz = view.getFloat32(off + 8, true);

        for (let v = 0; v < 3; v++) {
          const vOff = off + 12 + v * 12;
          const dst = i * 9 + v * 3;
          positions[dst] = view.getFloat32(vOff, true);
          positions[dst + 1] = view.getFloat32(vOff + 4, true);
          positions[dst + 2] = view.getFloat32(vOff + 8, true);
          normals[dst] = nx;
          normals[dst + 1] = ny;
          normals[dst + 2] = nz;
        }
      }
      return {
        format: 'stl',
        positions,
        normals,
        vertexCount: triCount * 3,
        triangleCount: triCount,
      };
    }
  }

  const text = new TextDecoder('utf-8', { fatal: false }).decode(bytes);
  const positions: number[] = [];
  const normals: number[] = [];
  const triVerts: [number, number, number][] = [];
  let facetNormal: [number, number, number] | undefined;

  for (const rawLine of text.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line) continue;
    const parts = line.split(/\s+/);
    if (parts[0] === 'facet' && parts[1] === 'normal' && parts.length >= 5) {
      const nx = Number.parseFloat(parts[2]);
      const ny = Number.parseFloat(parts[3]);
      const nz = Number.parseFloat(parts[4]);
      if (Number.isFinite(nx) && Number.isFinite(ny) && Number.isFinite(nz)) {
        facetNormal = Math.hypot(nx, ny, nz) > 1e-8 ? [nx, ny, nz] : undefined;
      }
    } else if (parts[0] === 'vertex' && parts.length >= 4) {
      const x = Number.parseFloat(parts[1]);
      const y = Number.parseFloat(parts[2]);
      const z = Number.parseFloat(parts[3]);
      if (Number.isFinite(x) && Number.isFinite(y) && Number.isFinite(z)) {
        triVerts.push([x, y, z]);
        if (triVerts.length === 3) {
          pushTriangleWithNormal(
            positions,
            normals,
            triVerts[0][0],
            triVerts[0][1],
            triVerts[0][2],
            triVerts[1][0],
            triVerts[1][1],
            triVerts[1][2],
            triVerts[2][0],
            triVerts[2][1],
            triVerts[2][2],
            facetNormal,
          );
          triVerts.length = 0;
        }
      }
    } else if (parts[0] === 'endfacet') {
      triVerts.length = 0;
      facetNormal = undefined;
    }
  }

  const posArr = new Float32Array(positions);
  const normArr = new Float32Array(normals);
  const vertexCount = Math.floor(posArr.length / 3);
  return {
    format: 'stl',
    positions: posArr,
    normals: normArr,
    vertexCount,
    triangleCount: Math.floor(vertexCount / 3),
  };
}

export function parse3DMesh(bytes: Uint8Array, filename: string): Parsed3DMesh {
  const lower = filename.toLowerCase();
  if (lower.endsWith('.obj')) {
    const text = new TextDecoder('utf-8', { fatal: false }).decode(bytes);
    return parseObjMesh(text);
  }
  if (lower.endsWith('.stl')) {
    return parseStlMesh(bytes);
  }
  if (lower.endsWith('.u3d')) {
    return {
      format: 'u3d',
      positions: new Float32Array(0),
      normals: new Float32Array(0),
      vertexCount: 0,
      triangleCount: 0,
    };
  }
  return {
    format: 'unknown',
    positions: new Float32Array(0),
    normals: new Float32Array(0),
    vertexCount: 0,
    triangleCount: 0,
  };
}
