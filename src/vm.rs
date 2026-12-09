use crate::bytecode::*;
use crate::value::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{self, Write};
use std::rc::Rc;
use std::time::Instant;

const QNAN_PREFIX: u64 = 0xfff8_0000_0000_0000;
const TAG_MASK: u64 = 0xffff_0000_0000_0000;
const PAYLOAD48: u64 = 0x0000_ffff_ffff_ffff;

const TAG_HASH: u64 = 0xfff8_0000_0000_0000;
const TAG_INT: u64 = 0xfff9_0000_0000_0000;
const TAG_BOOL: u64 = 0xfffa_0000_0000_0000;
const TAG_NIL: u64 = 0xfffb_0000_0000_0000;
const TAG_STR: u64 = 0xfffc_0000_0000_0000;
const TAG_ARR: u64 = 0xfffd_0000_0000_0000;
const TAG_OBJ: u64 = 0xfffe_0000_0000_0000;
const TAG_BIGINT: u64 = 0xffff_0000_0000_0000;

const VAL_FALSE: Val = Val(TAG_BOOL);
const VAL_TRUE: Val = Val(TAG_BOOL | 1);
const VAL_NIL: Val = Val(TAG_NIL);

const I48_MIN: i64 = -(1i64 << 47);
const I48_MAX: i64 = (1i64 << 47) - 1;

/// 8-byte `Copy` IEEE-754 Quiet NaN-Boxed VM value (zero `Drop`, zero `Rc`, zero `RefCell`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Val(u64);

impl Val {
    #[inline(always)]
    fn from_f64(f: f64) -> Self {
        let bits = f.to_bits();
        if (bits & QNAN_PREFIX) == QNAN_PREFIX {
            Self(0x7ff8_0000_0000_0000)
        } else {
            Self(bits)
        }
    }

    #[inline(always)]
    fn from_bool(b: bool) -> Self {
        if b {
            VAL_TRUE
        } else {
            VAL_FALSE
        }
    }

    #[inline(always)]
    fn is_truthy(self) -> bool {
        self.0 != VAL_FALSE.0 && self.0 != VAL_NIL.0
    }

    #[inline(always)]
    fn is_float(self) -> bool {
        (self.0 & QNAN_PREFIX) != QNAN_PREFIX
    }

    #[inline(always)]
    fn as_f64_unchecked(self) -> f64 {
        f64::from_bits(self.0)
    }

    #[inline(always)]
    fn is_inline_int(self) -> bool {
        (self.0 & TAG_MASK) == TAG_INT
    }

    #[inline(always)]
    fn inline_int(self) -> i64 {
        (((self.0 & PAYLOAD48) << 16) as i64) >> 16
    }

    #[inline(always)]
    fn from_i48_unchecked(v: i64) -> Self {
        Self(TAG_INT | ((v as u64) & PAYLOAD48))
    }

    #[inline(always)]
    fn tag(self) -> u64 {
        self.0 & TAG_MASK
    }

    #[inline(always)]
    fn payload_u32(self) -> usize {
        (self.0 & 0xffff_ffff) as usize
    }
}

struct VmObj {
    class_id: u16,
    fields: Vec<Val>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum VmHashKey {
    Int(i64),
    FloatBits(u64),
    Bool(bool),
    Nil,
    Str(String),
    Obj(u32),
    Hash(u32),
    Arr(Vec<VmHashKey>),
}

#[derive(Default)]
struct VmHash {
    int_index: HashMap<i64, usize>,
    str_index: HashMap<String, usize>,
    other_index: HashMap<VmHashKey, usize>,
    entries: Vec<Option<(Val, Val)>>,
    len: usize,
}

impl VmHash {
    fn with_capacity(cap: usize) -> Self {
        Self {
            int_index: HashMap::new(),
            str_index: HashMap::new(),
            other_index: HashMap::new(),
            entries: Vec::with_capacity(cap),
            len: 0,
        }
    }
}

#[derive(Clone, Copy)]
struct CallFrame {
    func_id: u16,
    ip: usize,
    base: usize,
}

const INITIAL_STACK_SIZE: usize = 262_144;

pub struct VM {
    stack: Vec<Val>,
    frames: Vec<CallFrame>,
    globals: Vec<Val>,
    strings: Vec<String>,
    arrays: Vec<Vec<Val>>,
    hashes: Vec<VmHash>,
    objects: Vec<VmObj>,
    big_ints: Vec<i64>,
    boot_instant: Instant,
}

impl VM {
    pub fn new() -> Self {
        Self {
            stack: vec![VAL_NIL; INITIAL_STACK_SIZE],
            frames: Vec::with_capacity(8_192),
            globals: Vec::new(),
            strings: Vec::with_capacity(256),
            arrays: Vec::with_capacity(256),
            hashes: Vec::with_capacity(64),
            objects: Vec::with_capacity(1024),
            big_ints: Vec::new(),
            boot_instant: Instant::now(),
        }
    }

    #[inline(always)]
    fn box_int(&mut self, v: i64) -> Val {
        if (I48_MIN..=I48_MAX).contains(&v) {
            Val::from_i48_unchecked(v)
        } else {
            let id = self.big_ints.len() as u64;
            self.big_ints.push(v);
            Val(TAG_BIGINT | id)
        }
    }

    #[inline(always)]
    fn get_int(&self, v: Val) -> Option<i64> {
        if v.is_inline_int() {
            Some(v.inline_int())
        } else if v.tag() == TAG_BIGINT {
            Some(self.big_ints[v.payload_u32()])
        } else {
            None
        }
    }

    #[inline(always)]
    fn get_num_f64(&self, v: Val) -> Option<f64> {
        if v.is_float() {
            Some(v.as_f64_unchecked())
        } else if v.is_inline_int() {
            Some(v.inline_int() as f64)
        } else if v.tag() == TAG_BIGINT {
            Some(self.big_ints[v.payload_u32()] as f64)
        } else {
            None
        }
    }

    #[inline]
    fn alloc_str(&mut self, s: String) -> Val {
        let id = self.strings.len() as u64;
        self.strings.push(s);
        Val(TAG_STR | id)
    }

    #[inline]
    fn alloc_arr(&mut self, elems: Vec<Val>) -> Val {
        let id = self.arrays.len() as u64;
        self.arrays.push(elems);
        Val(TAG_ARR | id)
    }

    #[inline]
    fn alloc_hash(&mut self, h: VmHash) -> Val {
        let id = self.hashes.len() as u64;
        self.hashes.push(h);
        Val(TAG_HASH | id)
    }

    fn make_other_hash_key(&self, k: Val) -> VmHashKey {
        if let Some(iv) = self.get_int(k) {
            return VmHashKey::Int(iv);
        }
        if k.is_float() {
            let f = k.as_f64_unchecked();
            let bits = if f == 0.0 {
                0.0f64.to_bits()
            } else {
                f.to_bits()
            };
            return VmHashKey::FloatBits(bits);
        }
        match k.tag() {
            TAG_BOOL => VmHashKey::Bool(k.0 == VAL_TRUE.0),
            TAG_NIL => VmHashKey::Nil,
            TAG_STR => VmHashKey::Str(self.strings[k.payload_u32()].clone()),
            TAG_OBJ => VmHashKey::Obj(k.payload_u32() as u32),
            TAG_HASH => VmHashKey::Hash(k.payload_u32() as u32),
            TAG_ARR => {
                let items = self.arrays[k.payload_u32()]
                    .iter()
                    .map(|&x| self.make_other_hash_key(x))
                    .collect();
                VmHashKey::Arr(items)
            }
            _ => VmHashKey::Nil,
        }
    }

    #[inline]
    fn hash_find_slot(&self, hid: usize, k: Val) -> Option<usize> {
        let h = &self.hashes[hid];
        if let Some(iv) = self.get_int(k) {
            h.int_index.get(&iv).copied()
        } else if k.tag() == TAG_STR {
            let s = self.strings[k.payload_u32()].as_str();
            h.str_index.get(s).copied()
        } else {
            let ok = self.make_other_hash_key(k);
            h.other_index.get(&ok).copied()
        }
    }

    #[inline]
    fn hash_get(&self, hid: usize, k: Val) -> Option<Val> {
        let slot = self.hash_find_slot(hid, k)?;
        self.hashes[hid].entries[slot].map(|(_, v)| v)
    }

    #[inline]
    fn hash_set(&mut self, hid: usize, k: Val, v: Val) {
        if let Some(slot) = self.hash_find_slot(hid, k) {
            if let Some((orig_k, _)) = self.hashes[hid].entries[slot] {
                self.hashes[hid].entries[slot] = Some((orig_k, v));
                return;
            }
        }
        if let Some(iv) = self.get_int(k) {
            let h = &mut self.hashes[hid];
            let slot = h.entries.len();
            h.entries.push(Some((k, v)));
            h.int_index.insert(iv, slot);
            h.len += 1;
        } else if k.tag() == TAG_STR {
            let s = self.strings[k.payload_u32()].clone();
            let h = &mut self.hashes[hid];
            let slot = h.entries.len();
            h.entries.push(Some((k, v)));
            h.str_index.insert(s, slot);
            h.len += 1;
        } else {
            let ok = self.make_other_hash_key(k);
            let h = &mut self.hashes[hid];
            let slot = h.entries.len();
            h.entries.push(Some((k, v)));
            h.other_index.insert(ok, slot);
            h.len += 1;
        }
    }

    fn hash_delete(&mut self, hid: usize, k: Val) -> Option<Val> {
        let slot = if let Some(iv) = self.get_int(k) {
            self.hashes[hid].int_index.remove(&iv)
        } else if k.tag() == TAG_STR {
            let s = self.strings[k.payload_u32()].clone();
            self.hashes[hid].str_index.remove(&s)
        } else {
            let ok = self.make_other_hash_key(k);
            self.hashes[hid].other_index.remove(&ok)
        }?;
        let h = &mut self.hashes[hid];
        let old = h.entries[slot].take();
        if old.is_some() {
            h.len -= 1;
        }
        old.map(|(_, v)| v)
    }

    #[inline]
    fn alloc_obj(&mut self, class_id: u16, num_fields: usize) -> Val {
        let id = self.objects.len() as u64;
        self.objects.push(VmObj {
            class_id,
            fields: vec![VAL_NIL; num_fields],
        });
        Val(TAG_OBJ | id)
    }

    pub fn execute(&mut self, module: &BytecodeModule) -> Result<Value, String> {
        let stdout = io::stdout();
        let mut handle = io::BufWriter::new(stdout.lock());
        let res = self.run_with_writer(module, &mut handle)?;
        handle.flush().map_err(|e| e.to_string())?;
        Ok(res)
    }

    pub fn execute_capture(&mut self, module: &BytecodeModule) -> Result<(Value, String), String> {
        let mut buf: Vec<u8> = Vec::with_capacity(1024);
        let val = self.run_with_writer(module, &mut buf)?;
        let out = String::from_utf8_lossy(&buf).into_owned();
        Ok((val, out))
    }

    pub fn run_with_writer<W: Write>(
        &mut self,
        module: &BytecodeModule,
        out: &mut W,
    ) -> Result<Value, String> {
        self.frames.clear();
        self.strings.clear();
        self.arrays.clear();
        self.hashes.clear();
        self.objects.clear();
        self.big_ints.clear();
        self.globals.clear();
        self.globals.resize(module.global_names.len(), VAL_NIL);

        let mut const_pools: Vec<Vec<Val>> = Vec::with_capacity(module.functions.len());
        for f in &module.functions {
            let mut pool = Vec::with_capacity(f.constants.len());
            for c in &f.constants {
                let v = match c {
                    ConstVal::Int(i) => self.box_int(*i),
                    ConstVal::Float(fl) => Val::from_f64(*fl),
                    ConstVal::Str(s) => self.alloc_str(s.clone()),
                };
                pool.push(v);
            }
            const_pools.push(pool);
        }

        let mut func_id = module.main_func_id as usize;
        let mut ip: usize = 0;
        let mut base: usize = 0;
        let main_locals = module.functions[func_id].num_locals as usize;
        for s in &mut self.stack[0..main_locals] {
            *s = VAL_NIL;
        }
        let mut sp: usize = main_locals;

        loop {
            let op = module.functions[func_id].code[ip];
            ip += 1;

            match op {
                OpCode::LoadNil => {
                    self.stack[sp] = VAL_NIL;
                    sp += 1;
                }
                OpCode::LoadBool(b) => {
                    self.stack[sp] = Val::from_bool(b);
                    sp += 1;
                }
                OpCode::LoadSmallInt(i) => {
                    self.stack[sp] = Val::from_i48_unchecked(i as i64);
                    sp += 1;
                }
                OpCode::LoadConst(cidx) => {
                    self.stack[sp] = const_pools[func_id][cidx as usize];
                    sp += 1;
                }

                OpCode::GetLocal(slot) => {
                    self.stack[sp] = self.stack[base + slot as usize];
                    sp += 1;
                }
                OpCode::SetLocal(slot) => {
                    sp -= 1;
                    self.stack[base + slot as usize] = self.stack[sp];
                }
                OpCode::GetGlobal(gid) => {
                    self.stack[sp] = self.globals[gid as usize];
                    sp += 1;
                }
                OpCode::SetGlobal(gid) => {
                    sp -= 1;
                    self.globals[gid as usize] = self.stack[sp];
                }
                OpCode::GetField(fslot) => {
                    let self_val = self.stack[base];
                    let oid = self_val.payload_u32();
                    self.stack[sp] = self.objects[oid].fields[fslot as usize];
                    sp += 1;
                }
                OpCode::SetField(fslot) => {
                    sp -= 1;
                    let val = self.stack[sp];
                    let oid = self.stack[base].payload_u32();
                    self.objects[oid].fields[fslot as usize] = val;
                }

                OpCode::IncLocalImm { slot, delta } => {
                    let idx = base + slot as usize;
                    let cur = self.stack[idx];
                    if cur.is_inline_int() {
                        self.stack[idx] = self.box_int(cur.inline_int() + delta as i64);
                    } else if cur.is_float() {
                        self.stack[idx] = Val::from_f64(cur.as_f64_unchecked() + delta as f64);
                    } else if let Some(iv) = self.get_int(cur) {
                        self.stack[idx] = self.box_int(iv.wrapping_add(delta as i64));
                    } else {
                        return Err("TypeError in IncLocalImm".to_string());
                    }
                }
                OpCode::LocalAddImm { slot, imm } => {
                    let cur = self.stack[base + slot as usize];
                    if cur.is_inline_int() {
                        self.stack[sp] = self.box_int(cur.inline_int() + imm as i64);
                    } else if cur.is_float() {
                        self.stack[sp] = Val::from_f64(cur.as_f64_unchecked() + imm as f64);
                    } else {
                        let iv = self.get_int(cur).ok_or("TypeError in LocalAddImm")?;
                        self.stack[sp] = self.box_int(iv.wrapping_add(imm as i64));
                    }
                    sp += 1;
                }
                OpCode::LocalSubImm { slot, imm } => {
                    let cur = self.stack[base + slot as usize];
                    if cur.is_inline_int() {
                        self.stack[sp] = self.box_int(cur.inline_int() - imm as i64);
                    } else if cur.is_float() {
                        self.stack[sp] = Val::from_f64(cur.as_f64_unchecked() - imm as f64);
                    } else {
                        let iv = self.get_int(cur).ok_or("TypeError in LocalSubImm")?;
                        self.stack[sp] = self.box_int(iv.wrapping_sub(imm as i64));
                    }
                    sp += 1;
                }

                OpCode::AddLocalsToLocal { dst, a, b } => {
                    let va = self.stack[base + a as usize];
                    let vb = self.stack[base + b as usize];
                    let res = if va.is_inline_int() && vb.is_inline_int() {
                        self.box_int(va.inline_int() + vb.inline_int())
                    } else if va.is_float() && vb.is_float() {
                        Val::from_f64(va.as_f64_unchecked() + vb.as_f64_unchecked())
                    } else {
                        self.binary_add_slow(va, vb)?
                    };
                    self.stack[base + dst as usize] = res;
                }
                OpCode::SubLocalsToLocal { dst, a, b } => {
                    let va = self.stack[base + a as usize];
                    let vb = self.stack[base + b as usize];
                    let res = if va.is_inline_int() && vb.is_inline_int() {
                        self.box_int(va.inline_int() - vb.inline_int())
                    } else if va.is_float() && vb.is_float() {
                        Val::from_f64(va.as_f64_unchecked() - vb.as_f64_unchecked())
                    } else {
                        let af = self.get_num_f64(va).ok_or("TypeError in '-'")?;
                        let bf = self.get_num_f64(vb).ok_or("TypeError in '-'")?;
                        Val::from_f64(af - bf)
                    };
                    self.stack[base + dst as usize] = res;
                }
                OpCode::MulLocalsToLocal { dst, a, b } => {
                    let va = self.stack[base + a as usize];
                    let vb = self.stack[base + b as usize];
                    let res = if va.is_float() && vb.is_float() {
                        Val::from_f64(va.as_f64_unchecked() * vb.as_f64_unchecked())
                    } else if va.is_inline_int() && vb.is_inline_int() {
                        self.box_int(va.inline_int().wrapping_mul(vb.inline_int()))
                    } else {
                        self.binary_mul_slow(va, vb)?
                    };
                    self.stack[base + dst as usize] = res;
                }

                OpCode::ArrayGetLocal { arr_slot, idx_slot } => {
                    let arr_v = self.stack[base + arr_slot as usize];
                    let idx_v = self.stack[base + idx_slot as usize];
                    if arr_v.tag() == TAG_ARR {
                        let idx = if idx_v.is_inline_int() {
                            idx_v.inline_int()
                        } else {
                            self.get_int(idx_v).ok_or("Index must be Integer")?
                        };
                        let slice = &self.arrays[arr_v.payload_u32()];
                        let ridx = if idx >= 0 {
                            idx as usize
                        } else {
                            resolve_index(slice.len(), idx)
                        };
                        self.stack[sp] = slice.get(ridx).copied().unwrap_or(VAL_NIL);
                        sp += 1;
                    } else if arr_v.tag() == TAG_HASH {
                        self.stack[sp] =
                            self.hash_get(arr_v.payload_u32(), idx_v).unwrap_or(VAL_NIL);
                        sp += 1;
                    } else if arr_v.tag() == TAG_STR {
                        let idx = self.get_int(idx_v).ok_or("Index must be Integer")?;
                        let s = &self.strings[arr_v.payload_u32()];
                        let res = if let Some(ch) = string_char_at(s, idx) {
                            self.alloc_str(ch.to_string())
                        } else {
                            VAL_NIL
                        };
                        self.stack[sp] = res;
                        sp += 1;
                    } else {
                        return Err("TypeError: '[]' on non-indexable".to_string());
                    }
                }
                OpCode::ArraySetLocal { arr_slot, idx_slot } => {
                    sp -= 1;
                    let val = self.stack[sp];
                    let arr_v = self.stack[base + arr_slot as usize];
                    let idx_v = self.stack[base + idx_slot as usize];
                    if arr_v.tag() == TAG_ARR {
                        let idx = if idx_v.is_inline_int() {
                            idx_v.inline_int()
                        } else {
                            self.get_int(idx_v).ok_or("Index must be Integer")?
                        };
                        let vec = &mut self.arrays[arr_v.payload_u32()];
                        let ridx = if idx >= 0 {
                            idx as usize
                        } else {
                            resolve_index(vec.len(), idx)
                        };
                        if ridx >= vec.len() {
                            vec.resize(ridx + 1, VAL_NIL);
                        }
                        vec[ridx] = val;
                    } else if arr_v.tag() == TAG_HASH {
                        self.hash_set(arr_v.payload_u32(), idx_v, val);
                    } else {
                        return Err("TypeError: '[]=' on non-Array/Hash".to_string());
                    }
                }

                OpCode::Add => {
                    sp -= 1;
                    let b = self.stack[sp];
                    let a = self.stack[sp - 1];
                    self.stack[sp - 1] = if a.is_inline_int() && b.is_inline_int() {
                        self.box_int(a.inline_int() + b.inline_int())
                    } else if a.is_float() && b.is_float() {
                        Val::from_f64(a.as_f64_unchecked() + b.as_f64_unchecked())
                    } else {
                        self.binary_add_slow(a, b)?
                    };
                }
                OpCode::Sub => {
                    sp -= 1;
                    let b = self.stack[sp];
                    let a = self.stack[sp - 1];
                    self.stack[sp - 1] = if a.is_inline_int() && b.is_inline_int() {
                        self.box_int(a.inline_int() - b.inline_int())
                    } else if a.is_float() && b.is_float() {
                        Val::from_f64(a.as_f64_unchecked() - b.as_f64_unchecked())
                    } else if let (Some(ia), Some(ib)) = (self.get_int(a), self.get_int(b)) {
                        self.box_int(ia.wrapping_sub(ib))
                    } else {
                        let af = self.get_num_f64(a).ok_or("TypeError in '-'")?;
                        let bf = self.get_num_f64(b).ok_or("TypeError in '-'")?;
                        Val::from_f64(af - bf)
                    };
                }
                OpCode::Mul => {
                    sp -= 1;
                    let b = self.stack[sp];
                    let a = self.stack[sp - 1];
                    self.stack[sp - 1] = if a.is_float() && b.is_float() {
                        Val::from_f64(a.as_f64_unchecked() * b.as_f64_unchecked())
                    } else if a.is_inline_int() && b.is_inline_int() {
                        self.box_int(a.inline_int().wrapping_mul(b.inline_int()))
                    } else {
                        self.binary_mul_slow(a, b)?
                    };
                }
                OpCode::Div => {
                    sp -= 1;
                    let b = self.stack[sp];
                    let a = self.stack[sp - 1];
                    self.stack[sp - 1] = if a.is_float() && b.is_float() {
                        Val::from_f64(a.as_f64_unchecked() / b.as_f64_unchecked())
                    } else if let (Some(ia), Some(ib)) = (self.get_int(a), self.get_int(b)) {
                        if ib == 0 {
                            return Err("ZeroDivisionError".to_string());
                        }
                        self.box_int(rb_idiv(ia, ib))
                    } else {
                        let af = self.get_num_f64(a).ok_or("TypeError in '/'")?;
                        let bf = self.get_num_f64(b).ok_or("TypeError in '/'")?;
                        Val::from_f64(af / bf)
                    };
                }
                OpCode::Mod => {
                    sp -= 1;
                    let b = self.stack[sp];
                    let a = self.stack[sp - 1];
                    if let (Some(ia), Some(ib)) = (self.get_int(a), self.get_int(b)) {
                        if ib == 0 {
                            return Err("ZeroDivisionError".to_string());
                        }
                        self.stack[sp - 1] = self.box_int(rb_imod(ia, ib));
                    } else if a.tag() == TAG_STR {
                        let fmt_str = self.strings[a.payload_u32()].clone();
                        let args_vals: Vec<Value> = if b.tag() == TAG_ARR {
                            let raw = self.arrays[b.payload_u32()].clone();
                            raw.into_iter().map(|x| self.to_public_value(x)).collect()
                        } else {
                            vec![self.to_public_value(b)]
                        };
                        let s = rb_sprintf(&fmt_str, &args_vals, &module.class_names);
                        self.stack[sp - 1] = self.alloc_str(s);
                    } else {
                        let af = self.get_num_f64(a).ok_or("TypeError in '%'")?;
                        let bf = self.get_num_f64(b).ok_or("TypeError in '%'")?;
                        let r = af % bf;
                        let res = if r != 0.0 && ((r < 0.0) != (bf < 0.0)) {
                            r + bf
                        } else {
                            r
                        };
                        self.stack[sp - 1] = Val::from_f64(res);
                    }
                }
                OpCode::Pow => {
                    sp -= 1;
                    let b = self.stack[sp];
                    let a = self.stack[sp - 1];
                    if let (Some(ia), Some(ib)) = (self.get_int(a), self.get_int(b)) {
                        if ib >= 0 {
                            self.stack[sp - 1] = self.box_int(ia.wrapping_pow(ib as u32));
                        } else {
                            self.stack[sp - 1] = Val::from_f64((ia as f64).powf(ib as f64));
                        }
                    } else {
                        let af = self.get_num_f64(a).ok_or("TypeError in '**'")?;
                        let bf = self.get_num_f64(b).ok_or("TypeError in '**'")?;
                        self.stack[sp - 1] = Val::from_f64(af.powf(bf));
                    }
                }
                OpCode::BitAnd => {
                    sp -= 1;
                    let b = self.stack[sp];
                    let a = self.stack[sp - 1];
                    let ia = self.get_int(a).ok_or("TypeError in '&'")?;
                    let ib = self.get_int(b).ok_or("TypeError in '&'")?;
                    self.stack[sp - 1] = self.box_int(ia & ib);
                }
                OpCode::BitOr => {
                    sp -= 1;
                    let b = self.stack[sp];
                    let a = self.stack[sp - 1];
                    let ia = self.get_int(a).ok_or("TypeError in '|'")?;
                    let ib = self.get_int(b).ok_or("TypeError in '|'")?;
                    self.stack[sp - 1] = self.box_int(ia | ib);
                }
                OpCode::BitXor => {
                    sp -= 1;
                    let b = self.stack[sp];
                    let a = self.stack[sp - 1];
                    let ia = self.get_int(a).ok_or("TypeError in '^'")?;
                    let ib = self.get_int(b).ok_or("TypeError in '^'")?;
                    self.stack[sp - 1] = self.box_int(ia ^ ib);
                }
                OpCode::Shl => {
                    sp -= 1;
                    let b = self.stack[sp];
                    let a = self.stack[sp - 1];
                    if a.tag() == TAG_ARR {
                        self.arrays[a.payload_u32()].push(b);
                        self.stack[sp - 1] = a;
                    } else {
                        let ia = self.get_int(a).ok_or("TypeError in '<<'")?;
                        let ib = self.get_int(b).ok_or("TypeError in '<<'")?;
                        let res = if ib >= 0 {
                            ia << (ib as u32)
                        } else {
                            ia >> ((-ib) as u32)
                        };
                        self.stack[sp - 1] = self.box_int(res);
                    }
                }
                OpCode::Shr => {
                    sp -= 1;
                    let b = self.stack[sp];
                    let a = self.stack[sp - 1];
                    let ia = self.get_int(a).ok_or("TypeError in '>>'")?;
                    let ib = self.get_int(b).ok_or("TypeError in '>>'")?;
                    let res = if ib >= 0 {
                        ia >> (ib as u32)
                    } else {
                        ia << ((-ib) as u32)
                    };
                    self.stack[sp - 1] = self.box_int(res);
                }
                OpCode::Neg => {
                    let a = self.stack[sp - 1];
                    if a.is_inline_int() {
                        self.stack[sp - 1] = self.box_int(-a.inline_int());
                    } else if a.is_float() {
                        self.stack[sp - 1] = Val::from_f64(-a.as_f64_unchecked());
                    } else if let Some(ia) = self.get_int(a) {
                        self.stack[sp - 1] = self.box_int(ia.wrapping_neg());
                    } else {
                        return Err("TypeError in unary '-'".to_string());
                    }
                }
                OpCode::Not => {
                    self.stack[sp - 1] = Val::from_bool(!self.stack[sp - 1].is_truthy());
                }

                OpCode::Eq => {
                    sp -= 1;
                    let b = self.stack[sp];
                    let a = self.stack[sp - 1];
                    self.stack[sp - 1] = Val::from_bool(self.vals_equal(a, b));
                }
                OpCode::NotEq => {
                    sp -= 1;
                    let b = self.stack[sp];
                    let a = self.stack[sp - 1];
                    self.stack[sp - 1] = Val::from_bool(!self.vals_equal(a, b));
                }
                OpCode::Lt => {
                    sp -= 1;
                    let b = self.stack[sp];
                    let a = self.stack[sp - 1];
                    let r = if a.is_inline_int() && b.is_inline_int() {
                        a.inline_int() < b.inline_int()
                    } else if a.is_float() && b.is_float() {
                        a.as_f64_unchecked() < b.as_f64_unchecked()
                    } else {
                        self.cmp_lt_slow(a, b)?
                    };
                    self.stack[sp - 1] = Val::from_bool(r);
                }
                OpCode::Le => {
                    sp -= 1;
                    let b = self.stack[sp];
                    let a = self.stack[sp - 1];
                    let r = if a.is_inline_int() && b.is_inline_int() {
                        a.inline_int() <= b.inline_int()
                    } else if a.is_float() && b.is_float() {
                        a.as_f64_unchecked() <= b.as_f64_unchecked()
                    } else {
                        self.cmp_le_slow(a, b)?
                    };
                    self.stack[sp - 1] = Val::from_bool(r);
                }
                OpCode::Gt => {
                    sp -= 1;
                    let b = self.stack[sp];
                    let a = self.stack[sp - 1];
                    let r = if a.is_inline_int() && b.is_inline_int() {
                        a.inline_int() > b.inline_int()
                    } else if a.is_float() && b.is_float() {
                        a.as_f64_unchecked() > b.as_f64_unchecked()
                    } else {
                        self.cmp_lt_slow(b, a)?
                    };
                    self.stack[sp - 1] = Val::from_bool(r);
                }
                OpCode::Ge => {
                    sp -= 1;
                    let b = self.stack[sp];
                    let a = self.stack[sp - 1];
                    let r = if a.is_inline_int() && b.is_inline_int() {
                        a.inline_int() >= b.inline_int()
                    } else if a.is_float() && b.is_float() {
                        a.as_f64_unchecked() >= b.as_f64_unchecked()
                    } else {
                        self.cmp_le_slow(b, a)?
                    };
                    self.stack[sp - 1] = Val::from_bool(r);
                }

                OpCode::Jump(target) => {
                    ip = target as usize;
                }
                OpCode::JumpIfFalse(target) => {
                    sp -= 1;
                    if !self.stack[sp].is_truthy() {
                        ip = target as usize;
                    }
                }
                OpCode::JumpIfTrue(target) => {
                    sp -= 1;
                    if self.stack[sp].is_truthy() {
                        ip = target as usize;
                    }
                }
                OpCode::JumpIfLocalLtImm { slot, imm, target } => {
                    let v = self.stack[base + slot as usize];
                    let cond = if v.is_inline_int() {
                        v.inline_int() < imm as i64
                    } else {
                        self.get_num_f64(v).ok_or("TypeError in '<'")? < imm as f64
                    };
                    if cond {
                        ip = target as usize;
                    }
                }
                OpCode::JumpIfLocalGeImm { slot, imm, target } => {
                    let v = self.stack[base + slot as usize];
                    let cond = if v.is_inline_int() {
                        v.inline_int() >= imm as i64
                    } else {
                        self.get_num_f64(v).ok_or("TypeError in '>='")? >= imm as f64
                    };
                    if cond {
                        ip = target as usize;
                    }
                }
                OpCode::JumpIfLocalGeLocal {
                    a_slot,
                    b_slot,
                    target,
                } => {
                    let a = self.stack[base + a_slot as usize];
                    let b = self.stack[base + b_slot as usize];
                    let cond = if a.is_inline_int() && b.is_inline_int() {
                        a.inline_int() >= b.inline_int()
                    } else {
                        self.cmp_le_slow(b, a)?
                    };
                    if cond {
                        ip = target as usize;
                    }
                }
                OpCode::JumpIfLocalGtLocal {
                    a_slot,
                    b_slot,
                    target,
                } => {
                    let a = self.stack[base + a_slot as usize];
                    let b = self.stack[base + b_slot as usize];
                    let cond = if a.is_inline_int() && b.is_inline_int() {
                        a.inline_int() > b.inline_int()
                    } else {
                        self.cmp_lt_slow(b, a)?
                    };
                    if cond {
                        ip = target as usize;
                    }
                }

                OpCode::MakeArray(count) => {
                    let n = count as usize;
                    let elems = self.stack[sp - n..sp].to_vec();
                    sp -= n;
                    self.stack[sp] = self.alloc_arr(elems);
                    sp += 1;
                }
                OpCode::MakeArrayFill => {
                    let fill_val = self.stack[sp - 1];
                    let len_val = self.stack[sp - 2];
                    sp -= 2;
                    let len = self.get_int(len_val).ok_or("Invalid Array.new size")?;
                    let elems = vec![fill_val; len.max(0) as usize];
                    self.stack[sp] = self.alloc_arr(elems);
                    sp += 1;
                }
                OpCode::MakeRangeArray { inclusive } => {
                    let end_val = self.stack[sp - 1];
                    let start_val = self.stack[sp - 2];
                    sp -= 2;
                    let a = self
                        .get_int(start_val)
                        .ok_or("Range start must be Integer")?;
                    let b = self.get_int(end_val).ok_or("Range end must be Integer")?;
                    let upper = if inclusive { b.saturating_add(1) } else { b };
                    let cap = if upper > a { (upper - a) as usize } else { 0 };
                    let mut elems = Vec::with_capacity(cap);
                    let mut cur = a;
                    while cur < upper {
                        elems.push(self.box_int(cur));
                        cur += 1;
                    }
                    self.stack[sp] = self.alloc_arr(elems);
                    sp += 1;
                }
                OpCode::MakeHash(count) => {
                    let n = count as usize;
                    let total = n * 2;
                    let start_idx = sp - total;
                    let pairs: Vec<(Val, Val)> = (0..n)
                        .map(|i| {
                            (
                                self.stack[start_idx + i * 2],
                                self.stack[start_idx + i * 2 + 1],
                            )
                        })
                        .collect();
                    sp -= total;
                    let hid_val = self.alloc_hash(VmHash::with_capacity(n));
                    let hid = hid_val.payload_u32();
                    for (k, v) in pairs {
                        self.hash_set(hid, k, v);
                    }
                    self.stack[sp] = hid_val;
                    sp += 1;
                }
                OpCode::ArrayPushLocal(arr_slot) => {
                    sp -= 1;
                    let val = self.stack[sp];
                    let arr_v = self.stack[base + arr_slot as usize];
                    self.arrays[arr_v.payload_u32()].push(val);
                }
                OpCode::ArrayGet => {
                    sp -= 1;
                    let idx_v = self.stack[sp];
                    let obj_v = self.stack[sp - 1];
                    if obj_v.tag() == TAG_ARR {
                        let idx = self.get_int(idx_v).ok_or("Index must be Integer")?;
                        let slice = &self.arrays[obj_v.payload_u32()];
                        let ridx = resolve_index(slice.len(), idx);
                        self.stack[sp - 1] = slice.get(ridx).copied().unwrap_or(VAL_NIL);
                    } else if obj_v.tag() == TAG_HASH {
                        self.stack[sp - 1] =
                            self.hash_get(obj_v.payload_u32(), idx_v).unwrap_or(VAL_NIL);
                    } else if obj_v.tag() == TAG_STR {
                        let idx = self.get_int(idx_v).ok_or("Index must be Integer")?;
                        let s = &self.strings[obj_v.payload_u32()];
                        self.stack[sp - 1] = if let Some(ch) = string_char_at(s, idx) {
                            self.alloc_str(ch.to_string())
                        } else {
                            VAL_NIL
                        };
                    } else {
                        return Err("TypeError: '[]' on non-indexable".to_string());
                    }
                }
                OpCode::ArraySet => {
                    let val = self.stack[sp - 1];
                    let idx_v = self.stack[sp - 2];
                    let obj_v = self.stack[sp - 3];
                    sp -= 3;
                    if obj_v.tag() == TAG_ARR {
                        let idx = self.get_int(idx_v).ok_or("Index must be Integer")?;
                        let vec = &mut self.arrays[obj_v.payload_u32()];
                        let ridx = resolve_index(vec.len(), idx);
                        if ridx >= vec.len() {
                            vec.resize(ridx + 1, VAL_NIL);
                        }
                        vec[ridx] = val;
                    } else if obj_v.tag() == TAG_HASH {
                        self.hash_set(obj_v.payload_u32(), idx_v, val);
                    } else {
                        return Err("TypeError: '[]=' on non-Array/Hash".to_string());
                    }
                }
                OpCode::NewObject { class_id, argc } => {
                    let cls = &module.classes[class_id as usize];
                    let inst = self.alloc_obj(class_id, cls.field_names.len());
                    let n = argc as usize;

                    if let Some(init_fid) = cls.init_func_id {
                        let insert_pos = sp - n;
                        // Shift `n` arguments right by 1 slot to put `self` at `insert_pos`
                        self.stack.copy_within(insert_pos..sp, insert_pos + 1);
                        self.stack[insert_pos] = inst;
                        sp += 1;

                        self.frames.push(CallFrame {
                            func_id: func_id as u16,
                            ip,
                            base,
                        });
                        func_id = init_fid as usize;
                        ip = 0;
                        base = insert_pos;
                        let nlocals = module.functions[func_id].num_locals as usize;
                        while sp < base + nlocals {
                            self.stack[sp] = VAL_NIL;
                            sp += 1;
                        }
                    } else {
                        sp -= n;
                        self.stack[sp] = inst;
                        sp += 1;
                    }
                }

                OpCode::CallDirect {
                    func_id: target_fid,
                    argc,
                } => {
                    let new_base = sp - argc as usize;
                    self.frames.push(CallFrame {
                        func_id: func_id as u16,
                        ip,
                        base,
                    });
                    func_id = target_fid as usize;
                    ip = 0;
                    base = new_base;
                    let nlocals = module.functions[func_id].num_locals as usize;
                    if base + nlocals + 64 >= self.stack.len() {
                        self.stack.resize(self.stack.len() * 2, VAL_NIL);
                    }
                    while sp < base + nlocals {
                        self.stack[sp] = VAL_NIL;
                        sp += 1;
                    }
                }

                OpCode::CallMethod { method_sym, argc } => {
                    let recv_idx = sp - 1 - argc as usize;
                    let recv = self.stack[recv_idx];
                    if recv.tag() == TAG_OBJ {
                        let oid = recv.payload_u32();
                        let cid = self.objects[oid].class_id;
                        match module.classes[cid as usize]
                            .vtable
                            .get(method_sym as usize)
                            .copied()
                            .unwrap_or(MethodEntry::None)
                        {
                            MethodEntry::Getter(fslot) if argc == 0 => {
                                self.stack[recv_idx] = self.objects[oid].fields[fslot as usize];
                                continue;
                            }
                            MethodEntry::Setter(fslot) if argc == 1 => {
                                let val = self.stack[recv_idx + 1];
                                self.objects[oid].fields[fslot as usize] = val;
                                self.stack[recv_idx] = val;
                                sp = recv_idx + 1;
                                continue;
                            }
                            MethodEntry::Func(target_fid)
                            | MethodEntry::Getter(target_fid)
                            | MethodEntry::Setter(target_fid) => {
                                // Note: Getter/Setter only fall through here if wrong argc; use actual func_id if needed
                                if !matches!(
                                    module.classes[cid as usize].vtable[method_sym as usize],
                                    MethodEntry::Func(_)
                                ) {
                                    return Err(format!(
                                        "ArgumentError: wrong number of arguments for '{}'",
                                        module.method_names[method_sym as usize]
                                    ));
                                }
                                self.frames.push(CallFrame {
                                    func_id: func_id as u16,
                                    ip,
                                    base,
                                });
                                func_id = target_fid as usize;
                                ip = 0;
                                base = recv_idx;
                                let nlocals = module.functions[func_id].num_locals as usize;
                                if base + nlocals + 64 >= self.stack.len() {
                                    self.stack.resize(self.stack.len() * 2, VAL_NIL);
                                }
                                while sp < base + nlocals {
                                    self.stack[sp] = VAL_NIL;
                                    sp += 1;
                                }
                                continue;
                            }
                            MethodEntry::None => {
                                return Err(format!(
                                    "NoMethodError: undefined method '{}' for {}",
                                    module.method_names[method_sym as usize],
                                    module.class_names[cid as usize]
                                ));
                            }
                        }
                    }

                    let mname = module.method_names[method_sym as usize].as_str();
                    let res = self.exec_builtin_method(
                        mname,
                        &mut sp,
                        argc as usize,
                        &module.class_names,
                    )?;
                    self.stack[sp] = res;
                    sp += 1;
                }

                OpCode::MathUnary(mop) => {
                    let arg = self.stack[sp - 1];
                    if mop == MathOp::Abs {
                        if arg.is_inline_int() {
                            self.stack[sp - 1] = self.box_int(arg.inline_int().abs());
                        } else if arg.is_float() {
                            self.stack[sp - 1] = Val::from_f64(arg.as_f64_unchecked().abs());
                        } else if let Some(iv) = self.get_int(arg) {
                            self.stack[sp - 1] = self.box_int(iv.abs());
                        }
                    } else {
                        let fv = self.get_num_f64(arg).ok_or("TypeError in Math")?;
                        let r = match mop {
                            MathOp::Sqrt => fv.sqrt(),
                            MathOp::Sin => fv.sin(),
                            MathOp::Cos => fv.cos(),
                            MathOp::Tan => fv.tan(),
                            MathOp::Log => fv.ln(),
                            MathOp::Exp => fv.exp(),
                            MathOp::Abs => fv.abs(),
                        };
                        self.stack[sp - 1] = Val::from_f64(r);
                    }
                }

                OpCode::ClockMonotonic => {
                    self.stack[sp] = Val::from_f64(self.boot_instant.elapsed().as_secs_f64());
                    sp += 1;
                }

                OpCode::BuildString(count) => {
                    let n = count as usize;
                    let start = sp - n;
                    let mut s = String::new();
                    for i in start..sp {
                        let v = self.stack[i];
                        s.push_str(&self.val_to_ruby_string(v, &module.class_names));
                    }
                    sp = start;
                    self.stack[sp] = self.alloc_str(s);
                    sp += 1;
                }

                OpCode::Sprintf(argc) => {
                    let n = argc as usize;
                    let args_start = sp - n;
                    let mut pub_args = Vec::with_capacity(n);
                    for i in args_start..sp {
                        pub_args.push(self.to_public_value(self.stack[i]));
                    }
                    let fmt_v = self.stack[args_start - 1];
                    let fmt_str = self.val_to_ruby_string(fmt_v, &module.class_names);
                    let formatted = rb_sprintf(&fmt_str, &pub_args, &module.class_names);
                    sp = args_start - 1;
                    self.stack[sp] = self.alloc_str(formatted);
                    sp += 1;
                }

                OpCode::Print {
                    newline,
                    inspect,
                    argc,
                } => {
                    let n = argc as usize;
                    if n == 0 {
                        if newline {
                            writeln!(out).map_err(|e| e.to_string())?;
                        }
                    } else {
                        let start = sp - n;
                        for i in start..sp {
                            let v = self.stack[i];
                            let text = if inspect {
                                self.to_public_value(v)
                                    .to_inspect_string(&module.class_names)
                            } else {
                                self.val_to_ruby_string(v, &module.class_names)
                            };
                            if newline {
                                writeln!(out, "{}", text).map_err(|e| e.to_string())?;
                            } else {
                                write!(out, "{}", text).map_err(|e| e.to_string())?;
                            }
                        }
                        sp = start;
                    }
                }

                OpCode::Dup => {
                    self.stack[sp] = self.stack[sp - 1];
                    sp += 1;
                }

                OpCode::Pop => {
                    sp -= 1;
                }

                OpCode::Return => {
                    sp -= 1;
                    let ret = self.stack[sp];
                    if let Some(caller) = self.frames.pop() {
                        sp = base;
                        func_id = caller.func_id as usize;
                        ip = caller.ip;
                        base = caller.base;
                        self.stack[sp] = ret;
                        sp += 1;
                    } else {
                        return Ok(self.to_public_value(ret));
                    }
                }
            }
        }
    }

    #[cold]
    fn binary_add_slow(&mut self, a: Val, b: Val) -> Result<Val, String> {
        if let (Some(ia), Some(ib)) = (self.get_int(a), self.get_int(b)) {
            return Ok(self.box_int(ia.wrapping_add(ib)));
        }
        if let (Some(fa), Some(fb)) = (self.get_num_f64(a), self.get_num_f64(b)) {
            return Ok(Val::from_f64(fa + fb));
        }
        if a.tag() == TAG_STR && b.tag() == TAG_STR {
            let mut s = self.strings[a.payload_u32()].clone();
            s.push_str(&self.strings[b.payload_u32()]);
            return Ok(self.alloc_str(s));
        }
        if a.tag() == TAG_ARR && b.tag() == TAG_ARR {
            let mut v = self.arrays[a.payload_u32()].clone();
            let rhs = self.arrays[b.payload_u32()].clone();
            v.extend(rhs);
            return Ok(self.alloc_arr(v));
        }
        Err("TypeError in '+'".to_string())
    }

    #[cold]
    fn binary_mul_slow(&mut self, a: Val, b: Val) -> Result<Val, String> {
        if let (Some(ia), Some(ib)) = (self.get_int(a), self.get_int(b)) {
            return Ok(self.box_int(ia.wrapping_mul(ib)));
        }
        if let (Some(fa), Some(fb)) = (self.get_num_f64(a), self.get_num_f64(b)) {
            return Ok(Val::from_f64(fa * fb));
        }
        if a.tag() == TAG_STR {
            if let Some(n) = self.get_int(b) {
                let s = if n > 0 {
                    self.strings[a.payload_u32()].repeat(n as usize)
                } else {
                    String::new()
                };
                return Ok(self.alloc_str(s));
            }
        }
        Err("TypeError in '*'".to_string())
    }

    #[inline]
    fn cmp_lt_slow(&self, a: Val, b: Val) -> Result<bool, String> {
        if let (Some(ia), Some(ib)) = (self.get_int(a), self.get_int(b)) {
            return Ok(ia < ib);
        }
        if let (Some(fa), Some(fb)) = (self.get_num_f64(a), self.get_num_f64(b)) {
            return Ok(fa < fb);
        }
        if a.tag() == TAG_STR && b.tag() == TAG_STR {
            return Ok(self.strings[a.payload_u32()] < self.strings[b.payload_u32()]);
        }
        Err("ArgumentError in comparison".to_string())
    }

    #[inline]
    fn cmp_le_slow(&self, a: Val, b: Val) -> Result<bool, String> {
        if let (Some(ia), Some(ib)) = (self.get_int(a), self.get_int(b)) {
            return Ok(ia <= ib);
        }
        if let (Some(fa), Some(fb)) = (self.get_num_f64(a), self.get_num_f64(b)) {
            return Ok(fa <= fb);
        }
        if a.tag() == TAG_STR && b.tag() == TAG_STR {
            return Ok(self.strings[a.payload_u32()] <= self.strings[b.payload_u32()]);
        }
        Err("ArgumentError in comparison".to_string())
    }

    fn vals_equal(&self, a: Val, b: Val) -> bool {
        if a == b && !a.is_float() {
            return true;
        }
        if let (Some(ia), Some(ib)) = (self.get_int(a), self.get_int(b)) {
            return ia == ib;
        }
        if let (Some(fa), Some(fb)) = (self.get_num_f64(a), self.get_num_f64(b)) {
            return fa == fb;
        }
        if a.tag() == TAG_STR && b.tag() == TAG_STR {
            return self.strings[a.payload_u32()] == self.strings[b.payload_u32()];
        }
        if a.tag() == TAG_ARR && b.tag() == TAG_ARR {
            let va = &self.arrays[a.payload_u32()];
            let vb = &self.arrays[b.payload_u32()];
            return va.len() == vb.len()
                && va
                    .iter()
                    .zip(vb.iter())
                    .all(|(&x, &y)| self.vals_equal(x, y));
        }
        if a.tag() == TAG_HASH && b.tag() == TAG_HASH {
            let ha_id = a.payload_u32();
            let hb_id = b.payload_u32();
            if self.hashes[ha_id].len != self.hashes[hb_id].len {
                return false;
            }
            for &(ka, va) in self.hashes[ha_id].entries.iter().flatten() {
                let Some(vb) = self.hash_get(hb_id, ka) else {
                    return false;
                };
                if !self.vals_equal(va, vb) {
                    return false;
                }
            }
            return true;
        }
        false
    }

    fn val_to_ruby_string(&self, v: Val, class_names: &[String]) -> String {
        if v.is_inline_int() {
            return v.inline_int().to_string();
        }
        if v.is_float() {
            return rb_format_float(v.as_f64_unchecked());
        }
        match v.tag() {
            TAG_BIGINT => self.big_ints[v.payload_u32()].to_string(),
            TAG_BOOL => (v.0 == VAL_TRUE.0).to_string(),
            TAG_NIL => String::new(),
            TAG_STR => self.strings[v.payload_u32()].clone(),
            _ => self.to_public_value(v).to_ruby_string(class_names),
        }
    }

    fn to_public_value(&self, v: Val) -> Value {
        if v.is_inline_int() {
            return Value::Int(v.inline_int());
        }
        if v.is_float() {
            return Value::Float(v.as_f64_unchecked());
        }
        match v.tag() {
            TAG_BIGINT => Value::Int(self.big_ints[v.payload_u32()]),
            TAG_BOOL => Value::Bool(v.0 == VAL_TRUE.0),
            TAG_NIL => Value::Nil,
            TAG_STR => Value::Str(Rc::new(self.strings[v.payload_u32()].clone())),
            TAG_ARR => {
                let items: Vec<Value> = self.arrays[v.payload_u32()]
                    .iter()
                    .map(|&x| self.to_public_value(x))
                    .collect();
                Value::Array(Rc::new(RefCell::new(items)))
            }
            TAG_HASH => {
                let pairs: Vec<(Value, Value)> = self.hashes[v.payload_u32()]
                    .entries
                    .iter()
                    .flatten()
                    .map(|&(k, val)| (self.to_public_value(k), self.to_public_value(val)))
                    .collect();
                Value::Hash(Rc::new(RefCell::new(pairs)))
            }
            TAG_OBJ => {
                let o = &self.objects[v.payload_u32()];
                let fields: Vec<Value> =
                    o.fields.iter().map(|&x| self.to_public_value(x)).collect();
                Value::Object(Rc::new(RefCell::new(ObjectInstance {
                    class_id: o.class_id,
                    fields,
                })))
            }
            _ => Value::Nil,
        }
    }

    fn exec_builtin_method(
        &mut self,
        mname: &str,
        sp: &mut usize,
        argc: usize,
        class_names: &[String],
    ) -> Result<Val, String> {
        let args_start = *sp - argc;
        let args: Vec<Val> = self.stack[args_start..*sp].to_vec();
        let recv = self.stack[args_start - 1];
        *sp = args_start - 1;

        match mname {
            "to_i" => {
                if let Some(iv) = self.get_int(recv) {
                    Ok(self.box_int(iv))
                } else if recv.is_float() {
                    Ok(self.box_int(recv.as_f64_unchecked() as i64))
                } else if recv.tag() == TAG_STR {
                    let parsed = self.strings[recv.payload_u32()]
                        .trim()
                        .parse::<i64>()
                        .unwrap_or(0);
                    Ok(self.box_int(parsed))
                } else {
                    Ok(Val::from_i48_unchecked(0))
                }
            }
            "to_f" => {
                if let Some(fv) = self.get_num_f64(recv) {
                    Ok(Val::from_f64(fv))
                } else if recv.tag() == TAG_STR {
                    let parsed = self.strings[recv.payload_u32()]
                        .trim()
                        .parse::<f64>()
                        .unwrap_or(0.0);
                    Ok(Val::from_f64(parsed))
                } else {
                    Ok(Val::from_f64(0.0))
                }
            }
            "to_s" => {
                let s = self.val_to_ruby_string(recv, class_names);
                Ok(self.alloc_str(s))
            }
            "to_a" => {
                if recv.tag() == TAG_ARR {
                    let cloned = self.arrays[recv.payload_u32()].clone();
                    Ok(self.alloc_arr(cloned))
                } else {
                    Err("NoMethodError: to_a".to_string())
                }
            }
            "abs" => {
                if let Some(iv) = self.get_int(recv) {
                    Ok(self.box_int(iv.abs()))
                } else if recv.is_float() {
                    Ok(Val::from_f64(recv.as_f64_unchecked().abs()))
                } else {
                    Err("NoMethodError: abs".to_string())
                }
            }
            "even?" => {
                let iv = self.get_int(recv).ok_or("NoMethodError: even?")?;
                Ok(Val::from_bool(iv % 2 == 0))
            }
            "odd?" => {
                let iv = self.get_int(recv).ok_or("NoMethodError: odd?")?;
                Ok(Val::from_bool(iv % 2 != 0))
            }
            "length" | "size" => {
                if recv.tag() == TAG_ARR {
                    Ok(self.box_int(self.arrays[recv.payload_u32()].len() as i64))
                } else if recv.tag() == TAG_HASH {
                    Ok(self.box_int(self.hashes[recv.payload_u32()].len as i64))
                } else if recv.tag() == TAG_STR {
                    Ok(self.box_int(self.strings[recv.payload_u32()].chars().count() as i64))
                } else {
                    Err("NoMethodError: length".to_string())
                }
            }
            "count" => {
                if recv.tag() == TAG_ARR {
                    if args.is_empty() {
                        Ok(self.box_int(self.arrays[recv.payload_u32()].len() as i64))
                    } else {
                        let target = args[0];
                        let n = self.arrays[recv.payload_u32()]
                            .iter()
                            .filter(|&&x| self.vals_equal(x, target))
                            .count() as i64;
                        Ok(self.box_int(n))
                    }
                } else if recv.tag() == TAG_HASH {
                    Ok(self.box_int(self.hashes[recv.payload_u32()].len as i64))
                } else {
                    Err("NoMethodError: count".to_string())
                }
            }
            "empty?" => {
                if recv.tag() == TAG_ARR {
                    Ok(Val::from_bool(self.arrays[recv.payload_u32()].is_empty()))
                } else if recv.tag() == TAG_HASH {
                    Ok(Val::from_bool(self.hashes[recv.payload_u32()].len == 0))
                } else if recv.tag() == TAG_STR {
                    Ok(Val::from_bool(self.strings[recv.payload_u32()].is_empty()))
                } else {
                    Err("NoMethodError: empty?".to_string())
                }
            }
            "first" => {
                if recv.tag() == TAG_ARR {
                    Ok(self.arrays[recv.payload_u32()]
                        .first()
                        .copied()
                        .unwrap_or(VAL_NIL))
                } else {
                    Err("NoMethodError: first".to_string())
                }
            }
            "last" => {
                if recv.tag() == TAG_ARR {
                    Ok(self.arrays[recv.payload_u32()]
                        .last()
                        .copied()
                        .unwrap_or(VAL_NIL))
                } else {
                    Err("NoMethodError: last".to_string())
                }
            }
            "push" => {
                if recv.tag() == TAG_ARR {
                    self.arrays[recv.payload_u32()].extend(args);
                    Ok(recv)
                } else {
                    Err("NoMethodError: push".to_string())
                }
            }
            "pop" => {
                if recv.tag() == TAG_ARR {
                    Ok(self.arrays[recv.payload_u32()].pop().unwrap_or(VAL_NIL))
                } else {
                    Err("NoMethodError: pop".to_string())
                }
            }
            "keys" => {
                if recv.tag() == TAG_HASH {
                    let ks: Vec<Val> = self.hashes[recv.payload_u32()]
                        .entries
                        .iter()
                        .flatten()
                        .map(|&(k, _)| k)
                        .collect();
                    Ok(self.alloc_arr(ks))
                } else {
                    Err("NoMethodError: keys".to_string())
                }
            }
            "values" => {
                if recv.tag() == TAG_HASH {
                    let vs: Vec<Val> = self.hashes[recv.payload_u32()]
                        .entries
                        .iter()
                        .flatten()
                        .map(|&(_, v)| v)
                        .collect();
                    Ok(self.alloc_arr(vs))
                } else {
                    Err("NoMethodError: values".to_string())
                }
            }
            "fetch" => {
                if recv.tag() == TAG_HASH {
                    let key = *args.first().ok_or("ArgumentError: fetch expects key")?;
                    if let Some(v) = self.hash_get(recv.payload_u32(), key) {
                        Ok(v)
                    } else if let Some(&def_val) = args.get(1) {
                        Ok(def_val)
                    } else {
                        Err("KeyError: key not found".to_string())
                    }
                } else {
                    Err("NoMethodError: fetch".to_string())
                }
            }
            "delete" => {
                if recv.tag() == TAG_HASH {
                    let key = *args.first().ok_or("ArgumentError: delete expects key")?;
                    Ok(self.hash_delete(recv.payload_u32(), key).unwrap_or(VAL_NIL))
                } else {
                    Err("NoMethodError: delete".to_string())
                }
            }
            "key?" | "has_key?" | "member?" => {
                if recv.tag() == TAG_HASH {
                    let needle = args.first().copied().unwrap_or(VAL_NIL);
                    Ok(Val::from_bool(
                        self.hash_find_slot(recv.payload_u32(), needle).is_some(),
                    ))
                } else {
                    Err(format!("NoMethodError: {}", mname))
                }
            }
            "sum" => {
                if recv.tag() == TAG_ARR {
                    let slice = &self.arrays[recv.payload_u32()];
                    let mut is_float = false;
                    let mut isum: i64 = 0;
                    let mut fsum: f64 = 0.0;
                    for &v in slice {
                        if let Some(iv) = self.get_int(v) {
                            if is_float {
                                fsum += iv as f64;
                            } else {
                                isum += iv;
                            }
                        } else if v.is_float() {
                            if !is_float {
                                is_float = true;
                                fsum = isum as f64;
                            }
                            fsum += v.as_f64_unchecked();
                        }
                    }
                    if is_float {
                        Ok(Val::from_f64(fsum))
                    } else {
                        Ok(self.box_int(isum))
                    }
                } else {
                    Err("NoMethodError: sum".to_string())
                }
            }
            "min" => {
                if recv.tag() == TAG_ARR {
                    let slice = &self.arrays[recv.payload_u32()];
                    if slice.is_empty() {
                        return Ok(VAL_NIL);
                    }
                    let mut best = slice[0];
                    for &v in &slice[1..] {
                        if self.cmp_lt_slow(v, best)? {
                            best = v;
                        }
                    }
                    Ok(best)
                } else {
                    Err("NoMethodError: min".to_string())
                }
            }
            "max" => {
                if recv.tag() == TAG_ARR {
                    let slice = &self.arrays[recv.payload_u32()];
                    if slice.is_empty() {
                        return Ok(VAL_NIL);
                    }
                    let mut best = slice[0];
                    for &v in &slice[1..] {
                        if self.cmp_lt_slow(best, v)? {
                            best = v;
                        }
                    }
                    Ok(best)
                } else {
                    Err("NoMethodError: max".to_string())
                }
            }
            "reverse" => {
                if recv.tag() == TAG_ARR {
                    let mut v = self.arrays[recv.payload_u32()].clone();
                    v.reverse();
                    Ok(self.alloc_arr(v))
                } else if recv.tag() == TAG_STR {
                    let rev: String = self.strings[recv.payload_u32()].chars().rev().collect();
                    Ok(self.alloc_str(rev))
                } else {
                    Err("NoMethodError: reverse".to_string())
                }
            }
            "upcase" => {
                if recv.tag() == TAG_STR {
                    let s = self.strings[recv.payload_u32()].to_uppercase();
                    Ok(self.alloc_str(s))
                } else {
                    Err("NoMethodError: upcase".to_string())
                }
            }
            "downcase" => {
                if recv.tag() == TAG_STR {
                    let s = self.strings[recv.payload_u32()].to_lowercase();
                    Ok(self.alloc_str(s))
                } else {
                    Err("NoMethodError: downcase".to_string())
                }
            }
            "include?" => {
                let needle = args.first().copied().unwrap_or(VAL_NIL);
                if recv.tag() == TAG_ARR {
                    let found = self.arrays[recv.payload_u32()]
                        .iter()
                        .any(|&x| self.vals_equal(x, needle));
                    Ok(Val::from_bool(found))
                } else if recv.tag() == TAG_HASH {
                    Ok(Val::from_bool(
                        self.hash_find_slot(recv.payload_u32(), needle).is_some(),
                    ))
                } else if recv.tag() == TAG_STR {
                    let ns = self.val_to_ruby_string(needle, class_names);
                    let found = self.strings[recv.payload_u32()].contains(&ns);
                    Ok(Val::from_bool(found))
                } else {
                    Err("NoMethodError: include?".to_string())
                }
            }
            _ => Err(format!("NoMethodError: undefined method '{}'", mname)),
        }
    }
}

impl Default for VM {
    fn default() -> Self {
        Self::new()
    }
}

#[inline(always)]
fn resolve_index(len: usize, idx: i64) -> usize {
    if idx < 0 {
        let adj = len as i64 + idx;
        if adj < 0 {
            usize::MAX
        } else {
            adj as usize
        }
    } else {
        idx as usize
    }
}

#[inline]
fn string_char_at(s: &str, idx: i64) -> Option<char> {
    if s.is_ascii() {
        let offset = if idx >= 0 {
            usize::try_from(idx).ok()?
        } else {
            s.len()
                .checked_sub(usize::try_from(idx.unsigned_abs()).ok()?)?
        };
        return s.as_bytes().get(offset).map(|&byte| byte as char);
    }
    if idx >= 0 {
        s.chars().nth(idx as usize)
    } else {
        s.chars().rev().nth((idx.unsigned_abs() - 1) as usize)
    }
}
