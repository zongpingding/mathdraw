// Render both variants using exactly the same canvas, transform and shipped renderer.
async function measure() {
  const images = {};
  const canvas = document.createElement('canvas');
  canvas.width = 540;
  canvas.height = 380;
  for (const [i,label,scale,cx,cy] of [[0,'cup',2.4,375,328],[4,'torus',2.5,466,245]]) {
    const frame = await theDoc.decodeFrame(i);
    const tx = canvas.width/2-scale*cx, ty = canvas.height/2-scale*cy;
    MdvaPlayer.renderFrameToCanvas2D(theDoc,frame,canvas,{scale,tx,ty,dpr:1});
    images[label] = canvas.toDataURL('image/png');
  }
  return images;
}
