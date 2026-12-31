# Chính sách quyền riêng tư

Đây là bản rút gọn bằng tiếng Việt. Bản đầy đủ và có giá trị ràng buộc là [bản tiếng Anh](/privacy/), trong đó liệt kê từng kết nối.

## Tóm tắt

- Không có tài khoản Zenith, không phân tích hành vi, không quảng cáo.
- Dữ liệu của bạn nằm trên máy của bạn. Chỉ có hai thứ được gửi tới máy chủ của tác giả: báo cáo sau khi ứng dụng gặp sự cố hoặc bị treo, và lượt đếm cài đặt, mỗi phiên bản một lần. Cả hai được bật sẵn và một công tắc tắt được cả hai.
- Zenith kết nối với YouTube Music, các nguồn lời bài hát và GitHub. Mọi thứ khác chỉ xảy ra khi bạn bật hoặc sử dụng.

## Những gì ở lại trên máy

Cài đặt, mục yêu thích, lịch sử nghe, bài tải về, ảnh bìa và lời đã lưu, plugin và một tệp nhật ký tối đa 2 MB. Nhật ký không chứa cookie, token, địa chỉ email hay tên người dùng của bạn. Trong phiên riêng tư, nhật ký không được ghi xuống ổ đĩa.

Sau khi đăng nhập Google, cookie của phiên nằm trong một tệp được mã hóa bằng tài khoản Windows, Chuỗi khóa của macOS, GNOME Keyring hoặc KWallet. Trên Linux không có kho khóa, tệp này không được mã hóa và phần cài đặt sẽ cho biết điều đó. Cookie chỉ được gửi tới Google và YouTube.

Để xóa tất cả, hãy đăng xuất rồi xóa các thư mục của Zenith. Đường dẫn có trong [bản tiếng Anh](/privacy/#data-on-your-computer).

## Những gì Zenith gửi khi bạn chưa bật gì

- YouTube Music và Google: các yêu cầu của bạn và cookie Google nếu bạn đã đăng nhập. YouTube đòi token trước khi phát, nên Zenith mở một trình phát YouTube trống trong cửa sổ ẩn. Trang đó không nhận cookie đăng nhập của bạn.
- Nguồn lời bài hát: tên bài, nghệ sĩ và độ dài. YouTube Music và Unison còn nhận mã của bài trên YouTube. Mỗi nguồn có công tắc riêng.
- GitHub: tìm và tải bản cập nhật cùng các bản sửa cho YouTube. Nếu GitHub không trả lời, Zenith hỏi zenithplayer.me.

## Những gì chỉ xảy ra khi bạn dùng

- Các dịch vụ đã liên kết như Last.fm, ListenBrainz, Spotify, Discord hoặc máy chủ nhạc của bạn nhận những gì bạn nghe hoặc yêu cầu.
- Dán liên kết vào ô tìm kiếm hoặc nhập playlist là gửi yêu cầu tới dịch vụ của liên kết đó. Nhận diện bài hát gửi dấu vân tay âm thanh tới Shazam, không gửi bản ghi.
- Phòng nghe chung, điều khiển qua internet và thư viện dùng chung được mã hóa khi đi qua ntfy.sh hoặc máy chủ của bạn. Máy chủ đó thấy địa chỉ IP nhưng không thấy nội dung.
- Loa hoặc TV nhận địa chỉ âm thanh, tên bài và ảnh bìa.
- Dịch lời bài hát gửi các dòng tới Google Dịch.
- Lời bạn gửi lên cơ sở dữ liệu công khai và bình luận trên YouTube thì ai cũng xem được.
- Karaoke và các tính năng dùng micro chạy ngay trên máy bạn. Chúng không ghi âm và không gửi gì.

Mỗi dịch vụ có chính sách riêng. [Danh sách kết nối đầy đủ](/privacy/#network-connections) bằng tiếng Anh.

## Báo cáo sự cố và lượt đếm cài đặt

Nếu Zenith gặp sự cố hoặc treo quá 10 giây, lần mở sau nó gửi báo cáo tới crash.zenithplayer.me, một máy chủ nhỏ do tonieninja vận hành. Bạn có thể tắt trong trình cài đặt Windows, ở màn hình đầu tiên hoặc trong phần cài đặt. Phiên riêng tư không bao giờ gửi báo cáo.

- Báo cáo gồm phiên bản Zenith và hệ điều hành, loại bộ xử lý, card đồ họa, vị trí lỗi trong mã, các plugin đang bật và 80 dòng nhật ký cuối, đã bỏ đường dẫn, liên kết, địa chỉ email, cookie và mã bài hát. Đôi khi có thêm ảnh chụp bộ nhớ của luồng bị lỗi, đã xóa hết trừ các địa chỉ mã.
- Lượt đếm cài đặt gồm phiên bản Zenith và hệ điều hành, loại bộ xử lý và cho biết đó là cài mới hay cập nhật. Không có mã định danh nào.
- Máy chủ không ghi địa chỉ IP. Báo cáo bị xóa sau 30 ngày, chỉ dùng để sửa lỗi, không bán và không chia sẻ.

Cơ sở pháp lý là lợi ích chính đáng trong việc giữ cho ứng dụng hoạt động (GDPR điều 6(1)(f)). Không có gì trong báo cáo chỉ ra bạn, nên không thể tìm hay xóa một báo cáo cụ thể theo yêu cầu.

## Trang web và tiện ích trình duyệt

zenithplayer.me không dùng cookie hay phân tích và không tải gì từ trang khác. Ngoại lệ duy nhất là trang điều khiển qua internet. Trang web nằm trên GitHub Pages, và GitHub giữ nhật ký máy chủ có địa chỉ IP.

Tiện ích Open in Zenith chỉ chạy trên các trang YouTube và không gửi gì qua mạng.

## Liên hệ

privacy@zenithplayer.me (tonieninja). Nếu ở EU, bạn cũng có thể khiếu nại với cơ quan bảo vệ dữ liệu.
