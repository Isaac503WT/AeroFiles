import React from 'react';
import {interpolate, spring, useCurrentFrame, useVideoConfig} from 'remotion';

export interface FeatureBadgeProps {
  eyebrow: string;
  title: string;
  subtitle: string;
  accent?: string;
  durationFrames: number;
}

export const FeatureBadge: React.FC<FeatureBadgeProps> = ({
  eyebrow,
  title,
  subtitle,
  accent = '#38bdf8',
  durationFrames,
}) => {
  const frame = useCurrentFrame();
  const {fps} = useVideoConfig();

  const enter = spring({
    frame,
    fps,
    config: {damping: 16, stiffness: 120, mass: 0.8},
  });
  const exit = spring({
    frame: frame - (durationFrames - 22),
    fps,
    config: {damping: 18, stiffness: 120},
  });

  const t = Math.max(0, Math.min(1, enter - exit));
  const blurPx = interpolate(t, [0, 1], [14, 0]);
  const translateY = interpolate(t, [0, 1], [-18, 0]);

  return (
    <div
      style={{
        position: 'absolute',
        top: 42,
        left: 64,
        zIndex: 30,
        opacity: t,
        transform: `translateY(${translateY}px)`,
        filter: `blur(${blurPx}px)`,
        display: 'flex',
        flexDirection: 'column',
        gap: 4,
        padding: '14px 20px',
        borderRadius: 14,
        background: 'rgba(5, 10, 22, 0.72)',
        backdropFilter: 'blur(16px)',
        WebkitBackdropFilter: 'blur(16px)',
        border: '1px solid rgba(255,255,255,0.12)',
        boxShadow: '0 18px 44px rgba(0,0,0,0.45)',
        maxWidth: 560,
      }}
    >
      <div
        style={{
          fontSize: 11,
          fontWeight: 700,
          letterSpacing: '0.1em',
          textTransform: 'uppercase',
          color: accent,
        }}
      >
        {eyebrow}
      </div>
      <div
        style={{
          fontSize: 28,
          fontWeight: 800,
          letterSpacing: '-0.025em',
          color: '#f8fafc',
          lineHeight: 1.1,
        }}
      >
        {title}
      </div>
      <div
        style={{
          fontSize: 15,
          fontWeight: 500,
          color: '#cbd5e1',
          marginTop: 2,
        }}
      >
        {subtitle}
      </div>
    </div>
  );
};
