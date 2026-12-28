# Cara menerbitkan Place It

1. Tes dulu modnya di HP.
2. Ambil screenshot di game, beri nama `screenshot.png`, taruh di folder `page/`.
3. Di github.com buat repository baru, pilih Public.
4. Unggah semua isi folder ini (bukan file zip-nya). Disarankan dari PC, supaya folder dan `.gitignore` ikut.
5. Daftarkan alamat repo di https://playsunrise.net/mods/submit dan tunggu diterima.
6. Di PC, pasang alat `cargo sunrise-mod` versi terbaru dari main, lalu di folder repo jalankan:

       cargo sunrise-mod release setup
       git add -A && git commit -s -m "Add release workflow" && git push
       cargo sunrise-mod release patch --check
       cargo sunrise-mod release patch

`patch` menaikkan versi menjadi 1.0.1. Jika `--check` menolak Cargo.lock, jalankan `cargo sunrise-mod pin 7a34d592d5da792abe8a003eaab564f2711a83fb`.
