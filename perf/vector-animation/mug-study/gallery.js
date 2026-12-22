// Capture the real player, including silhouette strokes and visible U/V lines.
async function measure() {
  const images = {};
  const canvas = document.createElement('canvas');
  canvas.width = 988;
  canvas.height = 748;
  for (const [t,label] of [[0,'mug'],[0.25,'morph'],[0.45,'torus'],[0.65,'return']]) {
    const frame = await theDoc.decodeFrame(Math.round(t * theDoc.footer.frameCount));
    MdvaPlayer.renderFrameToCanvas2D(theDoc, frame, canvas, {scale:1,tx:0,ty:0,dpr:1});
    images[label] = canvas.toDataURL('image/png');
  }
  return images;
}
