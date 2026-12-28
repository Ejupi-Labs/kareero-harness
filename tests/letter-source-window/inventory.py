"""Renderer pins for the fixed source trees. Review both replicas before enabling visits."""

IMAGES = {
    'assets/kareero-mark-B3JJ36A4.png': '7993ea922d81d30207e4cabc1f02d8937a5308b2165f12fc4fbed5b737f56633',
    'assets/vortex-TZ2F-ThR.png': 'ba8861e982324c7c5d2bde8c4a10d7dee36da909b778016f1b29cf69008ce02d',
    'assets/vortex-static-CXf2UleK.png': 'ee9d35ab4f01d9f27343c6e225657431e66125d1dd1b48540f354246dddcba20',
}
SUBJECTS = {
    'before': ('f19d8c27a2ebb9db4aed451399d590b00e6f868b', '878d2a13bfdc0c04e6feb01e257f405d3e8c7a1d', {
        **IMAGES,
        'index.html': '1745ed206581ef50d08c499f27ac0c4a1427935f463bc8cbbe14336ff25d91a2',
        'assets/index-99avoa1x.css': 'a48b9511879d9c6333264af9d5516a2e557f3e53cb823fd9e7fbcbb25bbea9f4',
        'assets/index-BBaSdh2b.js': '8f68d2d66449aa60957afc58644572b03db6a047cc39977080e404de7a79f6af',
    }),
    'current': ('5df0eb0daa49cf489e6d47b5795ac47f45273d46', 'e86bba4d3aa1c383490348e5c0a1c04aa0a8eb33', {
        **IMAGES,
        'assets/index-Ben5Sf3f.js': '7fbe86fad443b7e31e40881fc3ffb8f48e1587790c2fa470a1ffd7abc9486808',
        'assets/index-obedA33j.css': 'f2a2cc77ef9a6c25386fc64d0dd4058728c33f1661d45c61dd48d5f26204d68b',
        'index.html': '68326c5b035816e0cad1a020d63dd6f260a7b358b417bbbc1a6008b3f9003f81',
    }),
}
