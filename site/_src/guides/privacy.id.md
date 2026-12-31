# Kebijakan privasi

Ini versi singkat dalam bahasa Indonesia. Teks yang lengkap dan mengikat adalah [versi bahasa Inggris](/privacy/), yang menjelaskan setiap koneksi satu per satu.

## Singkatnya

- Tidak ada akun Zenith, analitik, atau iklan.
- Data Anda tetap di komputer Anda. Hanya dua hal yang dikirim ke server milik pembuatnya: laporan setelah aplikasi berhenti atau macet, dan hitungan pemasangan, sekali per versi. Keduanya aktif sejak awal dan satu sakelar mematikan keduanya.
- Zenith terhubung ke YouTube Music, sumber lirik, dan GitHub. Selain itu, tidak ada yang terjadi sebelum Anda mengaktifkan atau memakainya.

## Yang tetap di komputer

Setelan, favorit, riwayat dengar, unduhan, sampul dan lirik yang tersimpan, plugin, dan log hingga 2 MB. Log tidak berisi cookie, token, alamat email, atau nama pengguna Anda. Dalam sesi privat, log tidak ditulis ke disk.

Setelah masuk ke Google, cookie sesi disimpan dalam berkas yang dienkripsi dengan akun Windows Anda, Rantai Kunci macOS, GNOME Keyring, atau KWallet. Di Linux tanpa penyimpanan kunci, berkas itu tidak dienkripsi dan setelan memberi tahu Anda. Cookie hanya dikirim ke Google dan YouTube.

Untuk menghapus semuanya, keluar dari akun lalu hapus folder Zenith. Lokasinya ada di [versi bahasa Inggris](/privacy/#data-on-your-computer).

## Yang dikirim Zenith tanpa Anda mengaktifkan apa pun

- YouTube Music dan Google: permintaan Anda dan, jika sudah masuk, cookie Google Anda. YouTube meminta token sebelum memutar lagu, jadi Zenith membuka pemutar YouTube kosong di jendela tersembunyi. Halaman itu tidak menerima cookie masuk Anda.
- Sumber lirik: judul, artis, dan durasi lagu. YouTube Music dan Unison juga menerima ID YouTube-nya. Setiap sumber punya sakelar sendiri.
- GitHub: mencari dan mengunduh pembaruan serta perbaikan untuk YouTube. Jika GitHub tidak menjawab, Zenith bertanya ke zenithplayer.me.

## Yang hanya terjadi saat Anda memakainya

- Layanan yang tersambung, seperti Last.fm, ListenBrainz, Spotify, Discord, atau server musik Anda sendiri, menerima apa yang Anda dengar atau minta.
- Menempelkan tautan di pencarian atau mengimpor playlist berarti meminta data ke layanan asal tautan itu. Pengenalan lagu mengirim sidik jari audio ke Shazam, bukan rekamannya.
- Ruang dengar, remote lewat internet, dan pustaka bersama berjalan terenkripsi lewat ntfy.sh atau server Anda. Server itu melihat alamat IP, bukan isinya.
- Speaker atau TV menerima alamat audio, judul, dan sampul.
- Terjemahan lirik mengirim barisnya ke Google Terjemahan.
- Lirik yang Anda kirim ke basis data publik dan komentar di YouTube bisa dilihat semua orang.
- Karaoke dan fitur mikrofon lainnya bekerja di komputer Anda. Tidak ada yang direkam atau dikirim.

Setiap layanan punya kebijakan privasinya sendiri. [Daftar lengkap koneksi](/privacy/#network-connections) tersedia dalam bahasa Inggris.

## Laporan error dan hitungan pemasangan

Jika Zenith berhenti mendadak atau macet lebih dari 10 detik, saat dibuka lagi ia mengirim laporan ke crash.zenithplayer.me, server kecil yang dikelola tonieninja. Anda bisa mematikannya di penginstal Windows, di layar pertama, atau di setelan. Sesi privat tidak pernah mengirim laporan.

- Laporan berisi versi Zenith dan sistem, jenis prosesor, kartu grafis, letak kesalahan di kode, plugin yang aktif, dan 80 baris log terakhir tanpa jalur berkas, tautan, alamat email, cookie, atau ID lagu. Kadang disertakan juga cuplikan memori thread yang gagal, yang sudah dibersihkan dari semuanya kecuali alamat kode.
- Hitungan pemasangan berisi versi Zenith dan sistem, jenis prosesor, dan apakah itu pemasangan baru atau pembaruan. Tidak ada pengenal di dalamnya.
- Server tidak mencatat alamat IP. Laporan dihapus setelah 30 hari, hanya dipakai untuk memperbaiki bug, dan tidak dijual atau dibagikan.

Dasar hukumnya adalah kepentingan sah agar aplikasi tetap berfungsi (GDPR pasal 6(1)(f)). Tidak ada isi laporan yang menunjuk ke Anda, jadi satu laporan tertentu tidak bisa dicari atau dihapus atas permintaan.

## Situs dan ekstensi browser

zenithplayer.me tidak memakai cookie atau analitik dan tidak memuat apa pun dari situs lain. Satu-satunya pengecualian adalah halaman remote lewat internet. Situs ini ada di GitHub Pages, dan GitHub menyimpan log server yang berisi alamat IP.

Ekstensi Open in Zenith hanya bekerja di halaman YouTube dan tidak mengirim apa pun lewat jaringan.

## Kontak

privacy@zenithplayer.me (tonieninja). Di Uni Eropa Anda juga bisa mengadu ke otoritas perlindungan data.
