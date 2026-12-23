/** PNG への変換。大きな画像では時間がかかるので、画面の操作を止めないように別スレッドで行う */
const scope = self as unknown as { onmessage: (e: MessageEvent) => void; postMessage(data: unknown, transfer?: Transferable[]): void };

scope.onmessage = async ({ data }: MessageEvent<{ id: number; image: ImageBitmap }>) => {
  const { id, image } = data;
  try {
    const canvas = new OffscreenCanvas(image.width, image.height);
    canvas.getContext('2d')!.drawImage(image, 0, 0);
    image.close();
    const png = await (await canvas.convertToBlob({ type: 'image/png' })).arrayBuffer();
    scope.postMessage({ id, png }, [png]);
  } catch {
    scope.postMessage({ id });
  }
};
