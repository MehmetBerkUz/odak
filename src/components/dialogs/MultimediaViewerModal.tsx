import React, { useEffect, useRef, useState } from 'react';
import * as THREE from 'three';
import { Box, Loader2, RotateCcw, Volume2, Video, X } from 'lucide-react';
import { TR } from '../../i18n/tr';
import { isTauriRuntime, pdfApi } from '../../lib/ipc';
import { parse3DMesh, type Parsed3DMesh } from '../../lib/model3dParser';
import { useWorkspaceStore } from '../../state/workspaceStore';

function decodeBase64ToBytes(b64: string): Uint8Array {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) {
    out[i] = bin.charCodeAt(i);
  }
  return out;
}

export const MultimediaViewerModal: React.FC = () => {
  const { activeDocId, multimediaViewerTarget, setMultimediaViewerTarget } =
    useWorkspaceStore();

  const [loading, setLoading] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [blobUrl, setBlobUrl] = useState<string | null>(null);
  const [mesh, setMesh] = useState<Parsed3DMesh | null>(null);
  const [wireframe, setWireframe] = useState(false);

  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const orbitRef = useRef({ rotX: 0.35, rotY: 0.55, distance: 2.6 });
  const draggingRef = useRef<{ active: boolean; x: number; y: number }>({
    active: false,
    x: 0,
    y: 0,
  });

  useEffect(() => {
    if (!multimediaViewerTarget || !activeDocId || !isTauriRuntime()) return;
    let cancelled = false;
    let createdUrl: string | null = null;

    setLoading(true);
    setErrorMsg(null);
    setBlobUrl(null);
    setMesh(null);

    pdfApi
      .getMultimediaBase64(activeDocId, multimediaViewerTarget.annot_id)
      .then((extracted) => {
        if (cancelled) return;
        const bytes = decodeBase64ToBytes(extracted.base64_data);
        if (multimediaViewerTarget.kind === 'Model3D') {
          const parsed = parse3DMesh(bytes, extracted.filename);
          setMesh(parsed);
        } else {
          const copy = new Uint8Array(bytes.byteLength);
          copy.set(bytes);
          const blob = new Blob([copy], { type: extracted.mime_type });
          createdUrl = URL.createObjectURL(blob);
          setBlobUrl(createdUrl);
        }
        setLoading(false);
      })
      .catch((err) => {
        if (!cancelled) {
          setErrorMsg(String(err));
          setLoading(false);
        }
      });

    return () => {
      cancelled = true;
      if (createdUrl) {
        URL.revokeObjectURL(createdUrl);
      }
    };
  }, [activeDocId, multimediaViewerTarget]);

  useEffect(() => {
    if (
      !multimediaViewerTarget ||
      multimediaViewerTarget.kind !== 'Model3D' ||
      !mesh ||
      mesh.vertexCount === 0 ||
      !canvasRef.current
    ) {
      return;
    }

    const canvas = canvasRef.current;
    const width = canvas.clientWidth || 560;
    const height = canvas.clientHeight || 340;

    const renderer = new THREE.WebGLRenderer({ canvas, antialias: true });
    renderer.setSize(width, height, false);
    renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));

    const scene = new THREE.Scene();
    scene.background = new THREE.Color(0xf1f5f9);

    const camera = new THREE.PerspectiveCamera(45, width / height, 0.05, 100);

    const ambient = new THREE.AmbientLight(0xffffff, 0.7);
    scene.add(ambient);
    const dir1 = new THREE.DirectionalLight(0xffffff, 0.9);
    dir1.position.set(3, 5, 4);
    scene.add(dir1);
    const dir2 = new THREE.DirectionalLight(0xcbd5e1, 0.45);
    dir2.position.set(-4, -3, -2);
    scene.add(dir2);

    const geometry = new THREE.BufferGeometry();
    geometry.setAttribute('position', new THREE.BufferAttribute(mesh.positions, 3));
    geometry.setAttribute('normal', new THREE.BufferAttribute(mesh.normals, 3));
    geometry.computeBoundingBox();
    const bbox = geometry.boundingBox;
    if (bbox) {
      const center = new THREE.Vector3();
      const size = new THREE.Vector3();
      bbox.getCenter(center);
      bbox.getSize(size);
      const maxDim = Math.max(size.x, size.y, size.z, 1e-4);
      geometry.translate(-center.x, -center.y, -center.z);
      geometry.scale(1.6 / maxDim, 1.6 / maxDim, 1.6 / maxDim);
    }

    const material = new THREE.MeshStandardMaterial({
      color: 0x2563eb,
      roughness: 0.45,
      metalness: 0.15,
      wireframe,
      side: THREE.DoubleSide,
    });
    const meshObj = new THREE.Mesh(geometry, material);
    scene.add(meshObj);

    const grid = new THREE.GridHelper(3, 12, 0x94a3b8, 0xcbd5e1);
    grid.position.y = -0.9;
    scene.add(grid);

    let rafId = 0;
    const renderFrame = () => {
      const { rotX, rotY, distance } = orbitRef.current;
      meshObj.rotation.x = rotX;
      meshObj.rotation.y = rotY;
      camera.position.set(0, 0.35, distance);
      camera.lookAt(0, 0, 0);
      renderer.render(scene, camera);
      rafId = requestAnimationFrame(renderFrame);
    };
    rafId = requestAnimationFrame(renderFrame);

    return () => {
      cancelAnimationFrame(rafId);
      geometry.dispose();
      material.dispose();
      grid.dispose();
      renderer.dispose();
    };
  }, [mesh, wireframe, multimediaViewerTarget]);

  if (!multimediaViewerTarget) return null;

  const title =
    multimediaViewerTarget.kind === 'Audio'
      ? TR.multimediaViewer.titleAudio
      : multimediaViewerTarget.kind === 'Video'
        ? TR.multimediaViewer.titleVideo
        : TR.multimediaViewer.title3D;

  return (
    <div className="fixed inset-0 z-50 bg-slate-900/50 flex items-center justify-center p-4">
      <div className="w-full max-w-2xl bg-white rounded-lg border border-slate-300 shadow-2xl overflow-hidden text-xs">
        <div className="flex items-center justify-between px-4 py-3 bg-slate-50 border-b border-slate-200">
          <div className="flex items-center gap-2 font-bold text-slate-900 text-sm">
            {multimediaViewerTarget.kind === 'Audio' && (
              <Volume2 className="w-4 h-4 text-blue-700" />
            )}
            {multimediaViewerTarget.kind === 'Video' && (
              <Video className="w-4 h-4 text-blue-700" />
            )}
            {multimediaViewerTarget.kind === 'Model3D' && (
              <Box className="w-4 h-4 text-blue-700" />
            )}
            <span>{title}</span>
          </div>
          <button
            type="button"
            onClick={() => setMultimediaViewerTarget(null)}
            className="p-1 rounded hover:bg-slate-200 text-slate-600"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-3">
          <div className="flex flex-wrap items-center gap-4 text-[11px] text-slate-600 bg-slate-50 px-3 py-2 rounded border border-slate-200">
            <span>
              <strong>{TR.multimediaViewer.fileInfo}</strong> {multimediaViewerTarget.filename}
            </span>
            <span>
              <strong>{TR.multimediaViewer.mimeInfo}</strong> {multimediaViewerTarget.mime_type}
            </span>
          </div>

          {loading ? (
            <div className="py-12 flex items-center justify-center gap-2 text-slate-600">
              <Loader2 className="w-5 h-5 animate-spin text-blue-700" />
              <span>{TR.multimediaViewer.loading}</span>
            </div>
          ) : errorMsg ? (
            <div className="p-4 rounded bg-red-50 border border-red-200 text-red-800">
              {errorMsg}
            </div>
          ) : multimediaViewerTarget.kind === 'Audio' && blobUrl ? (
            <div className="py-6">
              <audio controls className="w-full" src={blobUrl} />
            </div>
          ) : multimediaViewerTarget.kind === 'Video' && blobUrl ? (
            <video controls className="w-full max-h-[380px] rounded bg-black" src={blobUrl} />
          ) : multimediaViewerTarget.kind === 'Model3D' && mesh ? (
            mesh.vertexCount > 0 ? (
              <div className="space-y-2">
                <div className="flex items-center justify-between">
                  <span className="text-[11px] text-slate-600">
                    {TR.multimediaViewer.orbitHint} ({TR.multimediaViewer.verticesInfo}{' '}
                    {mesh.vertexCount} · {TR.multimediaViewer.trianglesInfo}{' '}
                    {mesh.triangleCount})
                  </span>
                  <div className="flex items-center gap-2">
                    <label className="inline-flex items-center gap-1 cursor-pointer">
                      <input
                        type="checkbox"
                        checked={wireframe}
                        onChange={(e) => setWireframe(e.target.checked)}
                      />
                      <span>{TR.multimediaViewer.wireframe}</span>
                    </label>
                    <button
                      type="button"
                      onClick={() => {
                        orbitRef.current = { rotX: 0.35, rotY: 0.55, distance: 2.6 };
                      }}
                      className="inline-flex items-center gap-1 px-2 py-1 rounded border border-slate-300 hover:bg-slate-100"
                    >
                      <RotateCcw className="w-3 h-3" />
                      {TR.multimediaViewer.resetCamera}
                    </button>
                  </div>
                </div>
                <canvas
                  ref={canvasRef}
                  width={600}
                  height={340}
                  onPointerDown={(e) => {
                    draggingRef.current = { active: true, x: e.clientX, y: e.clientY };
                  }}
                  onPointerMove={(e) => {
                    if (!draggingRef.current.active) return;
                    const dx = e.clientX - draggingRef.current.x;
                    const dy = e.clientY - draggingRef.current.y;
                    draggingRef.current = { active: true, x: e.clientX, y: e.clientY };
                    orbitRef.current.rotY += dx * 0.01;
                    orbitRef.current.rotX = Math.max(
                      -1.5,
                      Math.min(1.5, orbitRef.current.rotX + dy * 0.01),
                    );
                  }}
                  onPointerUp={() => {
                    draggingRef.current.active = false;
                  }}
                  onPointerLeave={() => {
                    draggingRef.current.active = false;
                  }}
                  onWheel={(e) => {
                    e.preventDefault();
                    orbitRef.current.distance = Math.max(
                      1.0,
                      Math.min(8.0, orbitRef.current.distance + e.deltaY * 0.002),
                    );
                  }}
                  className="w-full h-[340px] rounded border border-slate-300 cursor-grab active:cursor-grabbing block"
                />
              </div>
            ) : (
              <div className="p-6 rounded border border-slate-200 bg-slate-50 text-slate-700 text-center">
                {TR.multimediaViewer.u3dNotice}
              </div>
            )
          ) : null}
        </div>

        <div className="px-4 py-2.5 bg-slate-50 border-t border-slate-200 flex justify-end">
          <button
            type="button"
            onClick={() => setMultimediaViewerTarget(null)}
            className="px-3 py-1.5 rounded border border-slate-300 text-slate-700 hover:bg-slate-100"
          >
            {TR.multimediaViewer.close}
          </button>
        </div>
      </div>
    </div>
  );
};
