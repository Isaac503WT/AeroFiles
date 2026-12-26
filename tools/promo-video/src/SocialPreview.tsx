import React from 'react';
import {AbsoluteFill, Img, staticFile} from 'remotion';

const DOT_COLORS = [
  '#38bdf8', '#facc15', '#fb923c', '#fb7185', '#34d399',
  '#2dd4bf', '#22d3ee', '#60a5fa', '#818cf8', '#a78bfa', '#e879f9', '#cbd5e1',
];

const PILLS: Array<{label: string; color: string}> = [
  {label: 'Búsqueda profunda', color: '#38bdf8'},
  {label: 'Terminal ConPTY', color: '#34d399'},
  {label: 'Aero Rename', color: '#facc15'},
  {label: 'DirectLook JSON', color: '#818cf8'},
  {label: 'Aero Rules Daemon', color: '#2dd4bf'},
  {label: 'WinGet · Scoop · Auto-Update', color: '#fb7185'},
];

export const SocialPreview: React.FC = () => {
  return (
    <AbsoluteFill
      style={{
        width: 1280,
        height: 640,
        fontFamily: '"Segoe UI Variable Display", "Segoe UI", system-ui, sans-serif',
        background: `
          radial-gradient(ellipse 60% 75% at 22% 28%, rgba(56, 189, 248, 0.24), transparent 65%),
          radial-gradient(ellipse 55% 70% at 88% 82%, rgba(99, 102, 241, 0.28), transparent 65%),
          radial-gradient(ellipse 45% 55% at 55% 12%, rgba(14, 165, 233, 0.14), transparent 70%),
          linear-gradient(135deg, #040c1a 0%, #071226 52%, #090c20 100%)
        `,
        overflow: 'hidden',
      }}
    >
      {/* Subtle dot grid */}
      <AbsoluteFill
        style={{
          backgroundImage: 'radial-gradient(rgba(148, 197, 255, 0.16) 1.25px, transparent 1.25px)',
          backgroundSize: '30px 30px',
          opacity: 0.45,
        }}
      />

      {/* Left Column: Branding & Features */}
      <div
        style={{
          position: 'absolute',
          left: 60,
          top: 66,
          width: 540,
          display: 'flex',
          flexDirection: 'column',
          gap: 18,
          zIndex: 10,
        }}
      >
        <div
          style={{
            display: 'inline-flex',
            alignSelf: 'flex-start',
            padding: '7px 16px',
            borderRadius: 999,
            background: 'linear-gradient(90deg, #0ea5e9, #38bdf8)',
            color: '#031224',
            fontSize: 13,
            fontWeight: 800,
            letterSpacing: '0.07em',
            textTransform: 'uppercase',
            boxShadow: '0 10px 28px rgba(56, 189, 248, 0.32)',
          }}
        >
          Rust + GPUI · Windows x64
        </div>

        <div style={{display: 'flex', alignItems: 'baseline', gap: 16, marginTop: 4}}>
          <span
            style={{
              fontSize: 78,
              fontWeight: 800,
              letterSpacing: '-0.035em',
              color: '#f8fafc',
              lineHeight: 1.0,
            }}
          >
            AeroFiles
          </span>
          <span
            style={{
              fontSize: 32,
              fontWeight: 700,
              color: '#38bdf8',
              letterSpacing: '-0.015em',
            }}
          >
            v0.6.0
          </span>
        </div>

        <div
          style={{
            fontSize: 22,
            lineHeight: 1.38,
            color: '#cbd5e1',
            maxWidth: 490,
          }}
        >
          El explorador de archivos ultrarrápido, limpio y personalizable para Windows.
        </div>

        {/* 15 Themes Color Strip */}
        <div style={{display: 'flex', alignItems: 'center', gap: 8, marginTop: 4}}>
          {DOT_COLORS.map((c) => (
            <span
              key={c}
              style={{
                width: 18,
                height: 18,
                borderRadius: 999,
                background: c,
                border: '1.5px solid rgba(255,255,255,0.28)',
                boxShadow: `0 0 12px ${c}55`,
              }}
            />
          ))}
          <span
            style={{
              marginLeft: 8,
              fontSize: 15,
              fontWeight: 700,
              color: '#e2e8f0',
            }}
          >
            15 temas oficiales
          </span>
        </div>

        {/* Feature Pills */}
        <div style={{display: 'flex', flexWrap: 'wrap', gap: 10, marginTop: 8}}>
          {PILLS.map((p) => (
            <span
              key={p.label}
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                gap: 7,
                padding: '7px 14px',
                borderRadius: 999,
                fontSize: 14,
                fontWeight: 600,
                color: '#f1f5f9',
                background: 'rgba(10, 20, 40, 0.72)',
                border: `1.5px solid ${p.color}88`,
                boxShadow: `0 6px 20px rgba(0,0,0,0.35), inset 0 1px 0 rgba(255,255,255,0.08)`,
              }}
            >
              <span
                style={{
                  width: 8,
                  height: 8,
                  borderRadius: 999,
                  background: p.color,
                  boxShadow: `0 0 8px ${p.color}`,
                }}
              />
              {p.label}
            </span>
          ))}
        </div>

        <div
          style={{
            marginTop: 18,
            fontSize: 14,
            fontWeight: 500,
            color: 'rgba(148, 163, 184, 0.9)',
          }}
        >
          github.com/Isaac503WT/AeroFiles · Licencia MIT
        </div>
      </div>

      {/* Right Column: Dual Floating Real v0.6.0 Windows */}
      {/* Back window: Aero Amber / Aero Rename */}
      <div
        style={{
          position: 'absolute',
          right: 48,
          top: 56,
          width: 550,
          height: 310,
          borderRadius: 12,
          overflow: 'hidden',
          border: '1.5px solid rgba(250, 204, 21, 0.65)',
          boxShadow: '0 32px 80px rgba(0,0,0,0.75), 0 0 42px rgba(250, 204, 21, 0.16)',
          background: '#050814',
          zIndex: 4,
        }}
      >
        <Img
          src={staticFile('banner/rename.png')}
          style={{width: '100%', height: '100%', objectFit: 'cover'}}
        />
      </div>

      {/* Front window: Aero OLED / Deep Search */}
      <div
        style={{
          position: 'absolute',
          right: 88,
          top: 238,
          width: 560,
          height: 315,
          borderRadius: 12,
          overflow: 'hidden',
          border: '1.5px solid rgba(56, 189, 248, 0.72)',
          boxShadow: '0 40px 95px rgba(0,0,0,0.88), 0 0 54px rgba(56, 189, 248, 0.22)',
          background: '#050814',
          zIndex: 6,
        }}
      >
        <Img
          src={staticFile('banner/search.png')}
          style={{width: '100%', height: '100%', objectFit: 'cover'}}
        />
      </div>
    </AbsoluteFill>
  );
};
