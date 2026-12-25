import React from 'react';
import {interpolate, spring, useCurrentFrame, useVideoConfig} from 'remotion';

export interface KeycapPillProps {
  keys: string[];
  label?: string;
  startFrame: number;
  durationFrames?: number;
  accent?: string;
}

export const KeycapPill: React.FC<KeycapPillProps> = ({
  keys,
  label,
  startFrame,
  durationFrames = 110,
  accent = '#38bdf8',
}) => {
  const frame = useCurrentFrame();
  const {fps} = useVideoConfig();
  const rel = frame - startFrame;
  if (rel < -4 || rel > durationFrames + 18) return null;

  const enter = spring({
    frame: rel,
    fps,
    config: {damping: 15, stiffness: 130, mass: 0.75},
  });
  const exit = spring({
    frame: rel - durationFrames,
    fps,
    config: {damping: 18, stiffness: 120},
  });
  const press = spring({
    frame: rel - 14,
    fps,
    config: {damping: 14, stiffness: 220, mass: 0.6},
  });
  const release = spring({
    frame: rel - 28,
    fps,
    config: {damping: 14, stiffness: 170, mass: 0.6},
  });

  const visibility = Math.max(0, Math.min(1, enter - exit));
  const keyPressDepth = Math.max(0, press - release);
  const translateY = interpolate(visibility, [0, 1], [28, 0]);
  const scale = interpolate(keyPressDepth, [0, 1], [1, 0.94]);

  return (
    <div
      style={{
        position: 'absolute',
        bottom: 52,
        left: '50%',
        transform: `translate(-50%, ${translateY}px) scale(${scale})`,
        opacity: visibility,
        display: 'flex',
        alignItems: 'center',
        gap: 10,
        padding: '12px 20px',
        borderRadius: 999,
        background: 'rgba(6, 12, 24, 0.78)',
        backdropFilter: 'blur(18px)',
        WebkitBackdropFilter: 'blur(18px)',
        border: `1px solid ${accent}66`,
        boxShadow: `0 20px 50px rgba(0,0,0,0.55), 0 0 36px ${accent}33`,
        zIndex: 40,
      }}
    >
      {keys.map((k, idx) => (
        <React.Fragment key={k}>
          {idx > 0 && (
            <span
              style={{
                color: 'rgba(226, 232, 240, 0.5)',
                fontSize: 16,
                fontWeight: 600,
              }}
            >
              +
            </span>
          )}
          <span
            style={{
              display: 'inline-flex',
              alignItems: 'center',
              justifyContent: 'center',
              minWidth: k.length > 2 ? 64 : 40,
              height: 36,
              padding: '0 12px',
              borderRadius: 9,
              fontFamily: '"Cascadia Mono", "Segoe UI", monospace',
              fontSize: 16,
              fontWeight: 700,
              color: '#f8fafc',
              background:
                'linear-gradient(180deg, rgba(255,255,255,0.16) 0%, rgba(255,255,255,0.06) 100%)',
              border: '1px solid rgba(255,255,255,0.22)',
              boxShadow: `inset 0 -2px 0 rgba(0,0,0,0.45), 0 ${Math.round(
                2 * (1 - keyPressDepth)
              )}px 0 rgba(0,0,0,0.5)`,
              transform: `translateY(${keyPressDepth * 2}px)`,
            }}
          >
            {k}
          </span>
        </React.Fragment>
      ))}
      {label && (
        <span
          style={{
            marginLeft: 8,
            color: '#cbd5e1',
            fontSize: 15,
            fontWeight: 500,
            letterSpacing: '-0.01em',
          }}
        >
          {label}
        </span>
      )}
    </div>
  );
};
