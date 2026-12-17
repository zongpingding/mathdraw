from PIL import Image
import numpy as np
for name in ['page','svg']:
    a,b=[np.array(Image.open(f'{k}1/{name}.png').convert("RGB")).astype(float) for k in ('ref','ring')]
    d=np.abs(a-b)
    print(name, a.shape, 'changed',np.sum(d.max(axis=2)>0),'max',d.max(),'RMSE_255',np.sqrt(np.mean(d*d)), 'over_8',np.sum(d.max(axis=2)>8),'over_32',np.sum(d.max(axis=2)>32))
