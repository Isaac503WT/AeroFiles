import React from 'react';
import {spring, useCurrentFrame, useVideoConfig} from 'remotion';

export interface CameraKeyframe {
  frame: number;
  scale: number;
  originX: number; // percent 0..100
  originY: number; // percent 0..100
  rotateX?: number; // subtle deg
  rotateY?: number; // subtle deg
}

export interface SmartCameraProps {
  keyframes: CameraKeyframe[];
  children: React.ReactNode;
}

export const SmartCamera: React.FC<SmartCameraProps> = ({keyframes, children}) => {
  const frame = useCurrentFrame();
  const {fps} = useVideoConfig();

  let scale = keyframes[0]?.scale ?? 1;
  let originX = keyframes[0]?.originX ?? 50;
  let originY = keyframes[0]?.originY ?? 50;
  let rotateX = keyframes[0]?.rotateX ?? 0;
  let rotateY = keyframes[0]?.rotateY ?? 0;

  for (let i = 1; i < keyframes.length; i++) {
    const prev = keyframes[i - 1];
    const curr = keyframes[i];
    const progress = spring({
      frame: frame - curr.frame,
      fps,
      config: {damping: 16, stiffness: 120, mass: 0.9},
    });
    if (frame >= curr.frame) {
      scale = prev.scale + (curr.scale - prev.scale) * progress;
      originX = prev.originX + (curr.originX - prev.originX) * progress;
      originY = prev.originY + (curr.originY - prev.originY) * progress;
      const pRx = prev.rotateX ?? 0;
      const pRy = prev.rotateY ?? 0;
      const cRx = curr.rotateX ?? 0;
      const cRy = curr.rotateY ?? 0;
      rotateX = pRx + (cRx - pRx) * progress;
      rotateY = pRy + (cRy - pRy) * progress;
    }
  }

  return (
    <div
      style={{
        width: '100%',
        height: '100%',
        perspective: 1600,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
      }}
    >
      <div
        style={{
          width: 1520,
          height: 855,
          borderRadius: 16,
          overflow: 'hidden',
          border: '1px solid rgba(255,255,255,0.12)',
          boxShadow:
            '0 48px 120px -20px rgba(0, 0, 0, 0.85), 0 0 80px -24px rgba(56, 189, 248, 0.25)',
          transformOrigin: `${originX}% ${originY}%`,
          transform: `scale(${scale}) rotateX(${rotateX}deg) rotateY(${rotateY}deg)`,
          willChange: 'transform',
          background: '#050814',
        }}
      >
        {children}
      </div>
    </div>
  );
};
