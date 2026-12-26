pub use self::slab::*;
pub use self::zone::*;

pub(self) use self::arch::*;
pub(self) use self::bucket::*;
pub(self) use self::keg::*;

use crate::config::PAGE_SIZE;
use crate::vm::Vm;
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::alloc::Layout;
use core::num::NonZero;
use core::sync::atomic::AtomicBool;
use macros::bitflag;

#[cfg_attr(target_arch = "aarch64", path = "aarch64.rs")]
#[cfg_attr(target_arch = "x86_64", path = "x86_64.rs")]
mod arch;
mod bucket;
mod keg;
mod slab;
mod zone;

/// Implementation of UMA system.
pub struct Uma {
    vm: &'static Vm,
    bucket_enable: AtomicBool,
    bucket_keys: Box<[usize]>,    // bucket_size
    bucket_zones: Box<[UmaZone]>, // bucket_zones
}

impl Uma {
    /// `UMA_SMALLEST_UNIT`.
    const SMALLEST_UNIT: NonZero<usize> = NonZero::new(PAGE_SIZE.get() / 256).unwrap();

    /// `UMA_MAX_WASTE`.
    const MAX_WASTE: NonZero<usize> = NonZero::new(PAGE_SIZE.get() / 10).unwrap();
    const BUCKET_MAX: usize = 128;
    const BUCKET_SHIFT: usize = 4;

    /// `bucket_zones`.
    const BUCKET_SIZES: [usize; 4] = [16, 32, 64, 128];

    /// See `uma_startup` on the Orbis for a reference.
    ///
    /// # Reference offsets
    /// | Version | Offset |
    /// |---------|--------|
    /// |PS4 11.00|0x13CA70|
    pub fn new(vm: &'static Vm) -> &'static Self {
        let mut bucket_keys = Vec::new();
        let mut bucket_zones = Vec::with_capacity(Self::BUCKET_SIZES.len());
        let mut ki = 0;
        let uma = Box::leak(Box::new(Self {
            vm,
            bucket_enable: AtomicBool::new(true), // TODO: Use a proper value.
            bucket_keys: Default::default(),
            bucket_zones: Default::default(),
        }));

        // Create bucket zones.
        for (si, size) in Self::BUCKET_SIZES.into_iter().enumerate() {
            let items = Layout::array::<*mut u8>(size).unwrap();
            let layout = Layout::new::<BucketHdr>()
                .extend(items)
                .unwrap()
                .0
                .pad_to_align();

            bucket_zones.push(UmaZone::new(
                vm,
                &uma.bucket_enable,
                &[],
                &[],
                ZoneArgs {
                    name: format!("{size} Bucket"),
                    keg: None,
                    size: layout.size().try_into().unwrap(),
                    align: Some(layout.align() - 1),
                    flags: UmaFlags::Bucket | UmaFlags::Internal,
                },
            ));

            while ki <= size {
                bucket_keys.push(si);
                ki += 1 << Self::BUCKET_SHIFT;
            }
        }

        uma.bucket_keys = bucket_keys.into_boxed_slice();
        uma.bucket_zones = bucket_zones.into_boxed_slice();
        uma
    }

    /// `align` is the actual alignment **minus** one, which mean if you want each item to be 8
    /// bytes alignment this value need to be 7.
    ///
    /// See `uma_zcreate` on the Orbis for a reference.
    ///
    /// # Reference offsets
    /// | Version | Offset |
    /// |---------|--------|
    /// |PS4 11.00|0x13DC80|
    pub fn create_zone(
        &'static self,
        name: impl Into<String>,
        size: NonZero<usize>,
        align: Option<usize>,
        flags: impl Into<UmaFlags>,
    ) -> UmaZone {
        // The Orbis will allocate a new zone from masterzone_z. We choose to remove this since it
        // does not idomatic to Rust, which mean our uma_zone itself can live on the stack.
        UmaZone::new(
            self.vm,
            &self.bucket_enable,
            &self.bucket_keys,
            &self.bucket_zones,
            ZoneArgs {
                name: name.into(),
                keg: None,
                size,
                align,
                flags: flags.into(),
            },
        )
    }
}

/// Flags for [`Uma::create_zone()`].
#[bitflag(u32)]
pub enum UmaFlags {
    /// `UMA_ZONE_ZINIT`.
    ZInit = 0x2,
    /// `UMA_ZONE_OFFPAGE`.
    Offpage = 0x8,
    /// `UMA_ZONE_MALLOC`.
    Malloc = 0x10,
    /// `UMA_ZONE_MTXCLASS`.
    MtxClass = 0x40,
    /// `UMA_ZONE_VM`.
    Vm = 0x80,
    /// `UMA_ZONE_HASH`.
    Hash = 0x100,
    /// `UMA_ZONE_SECONDARY`.
    Secondary = 0x200,
    /// `UMA_ZONE_MAXBUCKET`.
    MaxBucket = 0x800,
    /// `UMA_ZONE_CACHESPREAD`.
    CacheSpread = 0x1000,
    /// `UMA_ZONE_VTOSLAB`.
    VToSlab = 0x2000,
    /// `UMA_ZFLAG_BUCKET`.
    Bucket = 0x2000000,
    /// `UMA_ZFLAG_INTERNAL`.
    Internal = 0x20000000,
    /// `UMA_ZFLAG_FULL`.
    Full = 0x40000000,
    /// `UMA_ZFLAG_CACHEONLY`.
    CacheOnly = 0x80000000,
}

/// Implementation of `malloc` flags.
#[bitflag(u32)]
pub enum Alloc {
    /// `M_NOWAIT`.
    NoWait = 0x1,
    /// `M_WAITOK`.
    Wait = 0x2,
    /// `M_ZERO`.
    Zero = 0x100,
    /// `M_NOVM`.
    NoVm = 0x200,
}
