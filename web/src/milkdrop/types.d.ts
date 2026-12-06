declare module "butterchurn" {
  export interface Visualizer {
    loadPreset(preset: object, blendTime: number): void;
    setRendererSize(width: number, height: number): void;
    render(opts?: {
      audioLevels?: {
        timeByteArray: Uint8Array;
        timeByteArrayL: Uint8Array;
        timeByteArrayR: Uint8Array;
      };
      elapsedTime?: number;
    }): void;
  }
  const butterchurn: {
    createVisualizer(
      audio: AudioContext,
      canvas: HTMLCanvasElement,
      opts: {
        width: number;
        height: number;
        pixelRatio?: number;
        textureRatio?: number;
      },
    ): Visualizer;
  };
  export default butterchurn;
}

declare module "milkdrop-preset-converter" {
  const converter: { convertPreset(text: string): Promise<object> };
  export default converter;
}
