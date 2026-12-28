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
    'current': ('206e0b5fdc010d0f8347fe84ed74a9a9f17ab035', '9895d8973eebcf0b11f0e60b332f6df9bc8cf047', {
        **IMAGES,
        'assets/index-BUhzFafq.js': 'ed48573caa30446c750fccf83c7603bded02ee118b613b41d0a43bfc820c208d',
        'assets/index-obedA33j.css': 'f2a2cc77ef9a6c25386fc64d0dd4058728c33f1661d45c61dd48d5f26204d68b',
        'index.html': 'b53e9d98ae45f04cacc4740b24aacde12d94d19c94901f245abdf872280511c3',
    }),
}
