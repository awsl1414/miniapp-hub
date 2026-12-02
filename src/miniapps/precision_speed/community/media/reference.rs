use super::*;
use sha2::{Digest, Sha256};

/// 原槽稳定引用标识：同一工作版/槽/代次在绑定与读图两侧总是同一标识。
///
/// 只有从同一处推导，才能让「绑定写下的 `reference_id`」与「读图复核的 `reference_id`」可比；
/// 任一侧自行拼装都会让已绑定的图在读取时被判成另一个引用。
pub(super) fn stable(work: Uuid, slot: Uuid, generation: Uuid) -> Uuid {
    let mut hash = Sha256::new();
    hash.update(b"precision-speed.community.forum-reference.v1\0");
    for id in [work, slot, generation] {
        hash.update(id.as_bytes());
    }
    let digest = hash.finalize();
    let mut id = [0_u8; 16];
    id.copy_from_slice(&digest[..16]);
    Uuid::from_bytes(id)
}
