import React from 'react';
import {
  AbsoluteFill,
  OffthreadVideo,
  Sequence,
  interpolate,
  spring,
  staticFile,
  useCurrentFrame,
  useVideoConfig,
} from 'remotion';
import {FeatureBadge} from './components/FeatureBadge';
import {KeycapPill} from './components/KeycapPill';
import {CameraKeyframe, SmartCamera} from './components/SmartCamera';
import {OutroCard} from './components/OutroCard';

const MeshBackground: React.FC = () => {
  const frame = useCurrentFrame();
  const driftA = Math.sin(frame / 140) * 8;
  const driftB = Math.cos(frame / 170) * 10;
  const driftC = Math.sin(frame / 210) * 6;

  return (
    <AbsoluteFill
      style={{
        background: `
          radial-gradient(ellipse 68% 58% at ${22 + driftA}% ${20 + driftC}%, rgba(56, 189, 248, 0.22), transparent 65%),
          radial-gradient(ellipse 64% 56% at ${78 + driftB}% ${75 - driftA}%, rgba(99, 102, 241, 0.24), transparent 65%),
          radial-gradient(ellipse 52% 48% at ${50 - driftC}% ${52 + driftB}%, rgba(14, 165, 233, 0.14), transparent 70%),
          linear-gradient(155deg, #02040a 0%, #050b18 50%, #020409 100%)
        `,
      }}
    >
      <AbsoluteFill
        style={{
          backgroundImage: 'radial-gradient(rgba(148, 197, 255, 0.08) 1px, transparent 1px)',
          backgroundSize: '32px 32px',
          opacity: 0.55,
        }}
      />
    </AbsoluteFill>
  );
};

interface SceneProps {
  clip: string;
  duration: number;
  eyebrow: string;
  title: string;
  subtitle: string;
  accent: string;
  keyframes: CameraKeyframe[];
  keycap?: {
    keys: string[];
    label: string;
    startFrame: number;
    durationFrames?: number;
  };
}

const ClipScene: React.FC<SceneProps> = ({
  clip,
  duration,
  eyebrow,
  title,
  subtitle,
  accent,
  keyframes,
  keycap,
}) => {
  const frame = useCurrentFrame();
  const {fps} = useVideoConfig();

  const enter = spring({
    frame,
    fps,
    config: {damping: 16, stiffness: 120},
  });
  const fadeOut = interpolate(frame, [duration - 16, duration], [1, 0], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });

  return (
    <AbsoluteFill style={{opacity: Math.min(enter, fadeOut)}}>
      <SmartCamera keyframes={keyframes}>
        <OffthreadVideo
          src={staticFile(`clips/${clip}`)}
          muted
          style={{width: '100%', height: '100%', objectFit: 'cover'}}
        />
      </SmartCamera>
      <FeatureBadge
        eyebrow={eyebrow}
        title={title}
        subtitle={subtitle}
        accent={accent}
        durationFrames={duration}
      />
      {keycap && (
        <KeycapPill
          keys={keycap.keys}
          label={keycap.label}
          startFrame={keycap.startFrame}
          durationFrames={keycap.durationFrames}
          accent={accent}
        />
      )}
    </AbsoluteFill>
  );
};

export const AeroFilesTour: React.FC = () => {
  return (
    <AbsoluteFill style={{fontFamily: '"Segoe UI Variable Display", "Segoe UI", system-ui, sans-serif'}}>
      <MeshBackground />

      {/* 1. Hero & Themes (0s - 6s) */}
      <Sequence from={0} durationInFrames={360}>
        <ClipScene
          clip="01-hero-themes.mp4"
          duration={360}
          eyebrow="AeroFiles v0.6.0 · Rust + GPUI"
          title="15 temas sobre Cristal"
          subtitle="OLED, Amber, Emerald y barra superior transparente acelerada por GPU."
          accent="#38bdf8"
          keyframes={[
            {frame: 0, scale: 0.96, originX: 50, originY: 50, rotateX: 1.5, rotateY: -1.5},
            {frame: 60, scale: 1.0, originX: 50, originY: 50, rotateX: 0.4, rotateY: -0.4},
            {frame: 180, scale: 1.18, originX: 60, originY: 54, rotateX: 0, rotateY: 0},
            {frame: 310, scale: 1.0, originX: 50, originY: 50, rotateX: 0, rotateY: 0},
          ]}
        />
      </Sequence>

      {/* 2. Deep Search (6s - 15s) */}
      <Sequence from={360} durationInFrames={540}>
        <ClipScene
          clip="02-deep-search.mp4"
          duration={540}
          eyebrow="Nuevo en v0.6.0"
          title="Búsqueda profunda paralela"
          subtitle="Contenido en archivos y filtros naturales size:, modified:, content:."
          accent="#38bdf8"
          keyframes={[
            {frame: 0, scale: 1.0, originX: 50, originY: 50, rotateX: 0, rotateY: 0},
            {frame: 60, scale: 1.32, originX: 50, originY: 36, rotateX: 1.0, rotateY: 0.5},
            {frame: 340, scale: 1.36, originX: 50, originY: 52, rotateX: 0.5, rotateY: -0.5},
            {frame: 480, scale: 1.02, originX: 50, originY: 50, rotateX: 0, rotateY: 0},
          ]}
          keycap={{
            keys: ['Ctrl', 'Alt', 'F'],
            label: 'Búsqueda profunda',
            startFrame: 22,
            durationFrames: 110,
          }}
        />
      </Sequence>

      {/* 3. DirectLook JSON/NDJSON (15s - 22s) */}
      <Sequence from={900} durationInFrames={420}>
        <ClipScene
          clip="03-directlook.mp4"
          duration={420}
          eyebrow="DirectLook Enriquecido"
          title="JSON tabular instantáneo"
          subtitle="Carga sin doble I/O, resaltado de sintaxis y metadatos de audio."
          accent="#818cf8"
          keyframes={[
            {frame: 0, scale: 1.0, originX: 50, originY: 50, rotateX: 0, rotateY: 0},
            {frame: 95, scale: 1.24, originX: 52, originY: 48, rotateX: 0.8, rotateY: -0.8},
            {frame: 340, scale: 1.0, originX: 50, originY: 50, rotateX: 0, rotateY: 0},
          ]}
          keycap={{
            keys: ['Espacio'],
            label: 'Vista rápida DirectLook',
            startFrame: 65,
            durationFrames: 95,
          }}
        />
      </Sequence>

      {/* 4. Aero Rename (22s - 31s) */}
      <Sequence from={1320} durationInFrames={540}>
        <ClipScene
          clip="04-aero-rename.mp4"
          duration={540}
          eyebrow="Aero Rename"
          title="Renombrado masivo en vivo"
          subtitle="Regex, numeración secuencial, limpieza de acentos y Antes → Después."
          accent="#facc15"
          keyframes={[
            {frame: 0, scale: 1.0, originX: 50, originY: 50, rotateX: 0, rotateY: 0},
            {frame: 140, scale: 1.28, originX: 52, originY: 54, rotateX: 1.0, rotateY: 0.8},
            {frame: 440, scale: 1.02, originX: 50, originY: 50, rotateX: 0, rotateY: 0},
          ]}
        />
      </Sequence>

      {/* 5. Integrated ConPTY Terminal (31s - 40s) */}
      <Sequence from={1860} durationInFrames={540}>
        <ClipScene
          clip="05-terminal.mp4"
          duration={540}
          eyebrow="ConPTY · 60 FPS Coalescing"
          title="Terminal integrada en GPUI"
          subtitle="Sincronizada con tu proyecto, virtualizada y respeta tu scroll manual."
          accent="#34d399"
          keyframes={[
            {frame: 0, scale: 1.0, originX: 50, originY: 50, rotateX: 0, rotateY: 0},
            {frame: 75, scale: 1.28, originX: 50, originY: 88, rotateX: 1.2, rotateY: -0.6},
            {frame: 440, scale: 1.0, originX: 50, originY: 50, rotateX: 0, rotateY: 0},
          ]}
          keycap={{
            keys: ['Ctrl', '`'],
            label: 'Terminal integrada',
            startFrame: 22,
            durationFrames: 110,
          }}
        />
      </Sequence>

      {/* 6. Dual Pane & AeroCloud/Drop (40s - 44s) */}
      <Sequence from={2400} durationInFrames={240}>
        <ClipScene
          clip="06-cloud-outro.mp4"
          duration={240}
          eyebrow="Productividad multi-panel"
          title="Panel doble · AeroCloud · Aero Drop"
          subtitle="Paleta de comandos con Git, nube real y reglas automáticas."
          accent="#38bdf8"
          keyframes={[
            {frame: 0, scale: 1.0, originX: 50, originY: 50, rotateX: 0.5, rotateY: 0.5},
            {frame: 120, scale: 1.12, originX: 50, originY: 42, rotateX: 0, rotateY: 0},
          ]}
        />
      </Sequence>

      {/* 7. Outro Card (44s - 48s) */}
      <Sequence from={2640} durationInFrames={240}>
        <OutroCard />
      </Sequence>
    </AbsoluteFill>
  );
};
