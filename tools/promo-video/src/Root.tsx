import React from 'react';
import {Composition} from 'remotion';
import {AeroFilesTour} from './AeroFilesTour';

export const FPS = 60;
export const TOTAL_FRAMES = 2880; // 48.0s @ 60fps

export const RemotionRoot: React.FC = () => {
  return (
    <Composition
      id="AeroFilesV06Tour"
      component={AeroFilesTour}
      durationInFrames={TOTAL_FRAMES}
      fps={FPS}
      width={1920}
      height={1080}
    />
  );
};
