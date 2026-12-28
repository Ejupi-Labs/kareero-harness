"""Exact renderer inventories reproduced from the two fixed source trees."""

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
    'current': ('f6b2adaec266680a3755afb0fc5fd2197dacafc8', 'a249021eb7e6879ef476f7f4a7d7e90ed991e4a6', {
        **IMAGES,
        'index.html': 'b1440fcd55c2de6601bacf3702c02ce0752ca6a90002d8b5604222e201bf0d4e',
        'assets/index-C7LtXLy3.css': 'fed9b74b720e6adc9bb689eb6dc21823fb0a1830ada744617654777297926e07',
        'assets/index-CibdA25I.js': 'db685c98b52ede1c1fb2a81740ca6795a253b726f2c0fb26bed35aac33965ade',
    }),
}
