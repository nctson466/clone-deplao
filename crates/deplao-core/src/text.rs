/// Chuyển đổi ký tự tiếng Việt có dấu (bao gồm cả `đ`/`Đ`) về ký tự Latin thường không dấu
/// để phục vụ tìm kiếm nhanh hội thoại/tin nhắn mà không cần thư viện ngoài nặng nề.
pub fn fold_vietnamese_char(ch: char) -> char {
    match ch {
        'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ầ' | 'ấ'
        | 'ẩ' | 'ẫ' | 'ậ' | 'À' | 'Á' | 'Ả' | 'Ã' | 'Ạ' | 'Ă' | 'Ằ' | 'Ắ' | 'Ẳ' | 'Ẵ' | 'Ặ'
        | 'Â' | 'Ầ' | 'Ấ' | 'Ẩ' | 'Ẫ' | 'Ậ' => 'a',

        'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' | 'È' | 'É' | 'Ẻ'
        | 'Ẽ' | 'Ẹ' | 'Ê' | 'Ề' | 'Ế' | 'Ể' | 'Ễ' | 'Ệ' => 'e',

        'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' | 'Ì' | 'Í' | 'Ỉ' | 'Ĩ' | 'Ị' => 'i',

        'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ' | 'ớ'
        | 'ở' | 'ỡ' | 'ợ' | 'Ò' | 'Ó' | 'Ỏ' | 'Õ' | 'Ọ' | 'Ô' | 'Ồ' | 'Ố' | 'Ổ' | 'Ỗ' | 'Ộ'
        | 'Ơ' | 'Ờ' | 'Ớ' | 'Ở' | 'Ỡ' | 'Ợ' => 'o',

        'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' | 'Ù' | 'Ú' | 'Ủ'
        | 'Ũ' | 'Ụ' | 'Ư' | 'Ừ' | 'Ứ' | 'Ử' | 'Ữ' | 'Ự' => 'u',

        'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' | 'Ỳ' | 'Ý' | 'Ỷ' | 'Ỹ' | 'Ỵ' => 'y',

        'đ' | 'Đ' => 'd',

        other => other.to_ascii_lowercase(),
    }
}

/// Chuẩn hóa chuỗi tiếng Việt về chữ thường không dấu (giữ nguyên khoảng trắng đơn).
pub fn normalize_vietnamese(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        out.push(fold_vietnamese_char(ch));
    }
    out
}

/// Kiểm tra `haystack` có khớp với từ khóa `query` hay không:
/// - Nếu `query` rỗng -> luôn khớp.
/// - Hỗ trợ gõ không dấu khớp chữ có dấu (ví dụ: `"dak lak"` khớp `"Đắk Lắk"`).
/// - Nếu người dùng chủ động gõ có dấu (ví dụ: `"Đỗ"`), ưu tiên so khớp chính xác theo chữ thường trước,
///   nếu query không chứa dấu mới so khớp dạng bỏ dấu.
pub fn matches_vietnamese_query(haystack: &str, query: &str) -> bool {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return true;
    }

    let query_has_non_ascii = !trimmed.is_ascii();
    if query_has_non_ascii {
        let lower_haystack = haystack.to_lowercase();
        let lower_query = trimmed.to_lowercase();
        lower_haystack.contains(&lower_query)
    } else {
        let norm_haystack = normalize_vietnamese(haystack);
        let norm_query = normalize_vietnamese(trimmed);
        norm_haystack.contains(&norm_query)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_all_vietnamese_vowel_groups_and_d_stroke() {
        assert_eq!(
            normalize_vietnamese("Nguyễn Văn Đạt - Đắk Lắk - Ghềnh Ráng - Khuỷu Tay"),
            "nguyen van dat - dak lak - ghenh rang - khuyu tay"
        );
        assert_eq!(
            normalize_vietnamese("Ẩm thực Huế & Phở Bò Ước Lễ"),
            "am thuc hue & pho bo uoc le"
        );
    }

    #[test]
    fn matches_unaccented_and_accented_queries_smartly() {
        let target = "Nhóm Đồ Án Tốt Nghiệp K68 - Đỗ Minh Quân";
        assert!(matches_vietnamese_query(target, "do an tot nghiep"));
        assert!(matches_vietnamese_query(target, "do minh quan"));
        assert!(matches_vietnamese_query(target, "Đỗ Minh"));
        assert!(!matches_vietnamese_query(target, "Đổ Minh"));
    }
}
