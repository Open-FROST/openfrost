//! Splits data codewords into Reed-Solomon blocks and interleaves data and parity bytes
//! (ISO/IEC 18004, section 7.6).

use super::rs;
use super::tables::BlockLayout;

/// Splits `data` according to `layout`, computes RS parity per block and interleaves all bytes.
#[allow(dead_code)] // Wired into `QrCode::encode` in the next commit.
pub(crate) fn interleave(data: &[u8], layout: BlockLayout) -> Vec<u8> {
    let block_count = layout.total_blocks();
    let mut data_blocks: Vec<&[u8]> = Vec::with_capacity(block_count);
    let mut ec_blocks: Vec<Vec<u8>> = Vec::with_capacity(block_count);
    let mut offset = 0;
    for idx in 0..block_count {
        let len = layout.short_data_len + usize::from(idx >= layout.short_blocks);
        let slice = data.get(offset..offset + len).unwrap_or(&[]);
        offset += slice.len();
        ec_blocks.push(rs::encode(slice, layout.ec_per_block));
        data_blocks.push(slice);
    }
    let max_data_len = layout.short_data_len + usize::from(layout.long_blocks > 0);
    let mut out = Vec::with_capacity(layout.total_codewords());
    for pos in 0..max_data_len {
        for block in &data_blocks {
            if let Some(&byte) = block.get(pos) {
                out.push(byte);
            }
        }
    }
    for pos in 0..layout.ec_per_block {
        for ec in &ec_blocks {
            if let Some(&byte) = ec.get(pos) {
                out.push(byte);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qr::tables::block_layout;
    use crate::qr::EcLevel;

    // Vectors from ZXing's `EncoderTestCase.testInterleaveWithECBytes`
    // (commit f9e9b43b48aeccadda7be770bacba2a9e2d247ca).
    #[test]
    fn zxing_interleave_vectors() {
        let data1 = [32, 65, 205, 69, 41, 220, 46, 128, 236];
        let expected1 = [
            32, 65, 205, 69, 41, 220, 46, 128, 236, 42, 159, 74, 221, 244, 169, 239, 150, 138, 70,
            237, 85, 224, 96, 74, 219, 61,
        ];
        assert_eq!(interleave(&data1, block_layout(1, EcLevel::H)), expected1);

        let data2 = [
            67, 70, 22, 38, 54, 70, 86, 102, 118, 134, 150, 166, 182, 198, 214, 230, 247, 7, 23,
            39, 55, 71, 87, 103, 119, 135, 151, 166, 22, 38, 54, 70, 86, 102, 118, 134, 150, 166,
            182, 198, 214, 230, 247, 7, 23, 39, 55, 71, 87, 103, 119, 135, 151, 160, 236, 17, 236,
            17, 236, 17, 236, 17,
        ];
        let expected2 = [
            67, 230, 54, 55, 70, 247, 70, 71, 22, 7, 86, 87, 38, 23, 102, 103, 54, 39, 118, 119,
            70, 55, 134, 135, 86, 71, 150, 151, 102, 87, 166, 160, 118, 103, 182, 236, 134, 119,
            198, 17, 150, 135, 214, 236, 166, 151, 230, 17, 182, 166, 247, 236, 198, 22, 7, 17,
            214, 38, 23, 236, 39, 17, 175, 155, 245, 236, 80, 146, 56, 74, 155, 165, 133, 142, 64,
            183, 132, 13, 178, 54, 132, 108, 45, 113, 53, 50, 214, 98, 193, 152, 233, 147, 50, 71,
            65, 190, 82, 51, 209, 199, 171, 54, 12, 112, 57, 113, 155, 117, 211, 164, 117, 30, 158,
            225, 31, 190, 242, 38, 140, 61, 179, 154, 214, 138, 147, 87, 27, 96, 77, 47, 187, 49,
            156, 214,
        ];
        assert_eq!(interleave(&data2, block_layout(5, EcLevel::Q)), expected2);
    }
}
