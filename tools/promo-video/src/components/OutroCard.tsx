import React from 'react';
import {AbsoluteFill, interpolate, spring, useCurrentFrame, useVideoConfig} from 'remotion';

export const OutroCard: React.FC = () => {
  const frame = useCurrentFrame();
  const {fps} = useVideoConfig();

  const logoSpring = spring({
    frame,
    fps,
    config: {damping: 14, stiffness: 120, mass: 0.75},
  });
  const textSpring = spring({
    frame: frame - 10,
    fps,
    config: {damping: 16, stiffness: 120},
  });
  const badgesSpring = spring({
    frame: frame - 20,
    fps,
    config: {damping: 16, stiffness: 120},
  });
  const cmdSpring = spring({
    frame: frame - 32,
    fps,
    config: {damping: 15, stiffness: 130},
  });

  return (
    <AbsoluteFill
      style={{
        alignItems: 'center',
        justifyContent: 'center',
        flexDirection: 'column',
        gap: 24,
        fontFamily: '"Segoe UI Variable Display", "Segoe UI", system-ui, sans-serif',
      }}
    >
      {/* Floating App Mark */}
      <div
        style={{
          width: 112,
          height: 112,
          borderRadius: 28,
          background: 'linear-gradient(135deg, #38bdf8 0%, #6366f1 100%)',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          fontSize: 60,
          fontWeight: 900,
          color: '#030816',
          boxShadow: '0 24px 80px rgba(56,189,248,0.45), inset 0 1px 0 rgba(255,255,255,0.5)',
          transform: `scale(${interpolate(logoSpring, [0, 1], [0.7, 1])})`,
          opacity: logoSpring,
        }}
      >
        A
      </div>

      {/* Title + Version */}
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          gap: 16,
          opacity: textSpring,
          transform: `translateY(${interpolate(textSpring, [0, 1], [22, 0])}px)`,
          filter: `blur(${interpolate(textSpring, [0, 1], [10, 0])}px)`,
        }}
      >
        <span
          style={{
            fontSize: 78,
            fontWeight: 800,
            letterSpacing: '-0.035em',
            background: 'linear-gradient(135deg, #ffffff 15%, #e2e8f0 55%, #38bdf8 100%)',
            WebkitBackgroundClip: 'text',
            color: 'transparent',
          }}
        >
          AeroFiles
        </span>
        <span
          style={{
            fontSize: 24,
            fontWeight: 700,
            padding: '8px 18px',
            borderRadius: 999,
            color: '#38bdf8',
            background: 'rgba(56,189,248,0.14)',
            border: '1px solid rgba(56,189,248,0.45)',
          }}
        >
          v0.6.0
        </span>
      </div>

      {/* Platform Badges */}
      <div
        style={{
          display: 'flex',
          gap: 12,
          opacity: badgesSpring,
          transform: `translateY(${interpolate(badgesSpring, [0, 1], [16, 0])}px)`,
        }}
      >
        {['Rust', 'GPUI', 'Windows x64', 'MIT License'].map((b) => (
          <span
            key={b}
            style={{
              padding: '8px 18px',
              borderRadius: 999,
              fontSize: 16,
              fontWeight: 600,
              color: '#e2e8f0',
              background: 'rgba(255,255,255,0.06)',
              border: '1px solid rgba(255,255,255,0.14)',
              backdropFilter: 'blur(12px)',
            }}
          >
            {b}
          </span>
        ))}
      </div>

      {/* Install Command */}
      <div
        style={{
          marginTop: 12,
          padding: '16px 28px',
          borderRadius: 14,
          background: 'rgba(4, 9, 20, 0.85)',
          border: '1px solid rgba(56,189,248,0.38)',
          boxShadow: '0 24px 60px rgba(0,0,0,0.55), 0 0 40px rgba(56,189,248,0.18)',
          fontFamily: '"Cascadia Mono", monospace',
          fontSize: 22,
          color: '#e2e8f0',
          opacity: cmdSpring,
          transform: `translateY(${interpolate(cmdSpring, [0, 1], [18, 0])}px)`,
        }}
      >
        <span style={{color: '#38bdf8'}}>$ </span>
        winget install Isaac503WT.AeroFiles
      </div>

      <div
        style={{
          fontSize: 17,
          color: '#94a3b8',
          opacity: cmdSpring,
        }}
      >
        isaac503wt.github.io/AeroFiles · github.com/Isaac503WT/AeroFiles
      </div>
    </AbsoluteFill>
  );
};
