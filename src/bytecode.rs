use std::fmt;

#[derive(Debug, Clone)]
pub enum ConstVal {
    Int(i64),
    Float(f64),
    Str(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MathOp {
    Sqrt,
    Sin,
    Cos,
    Tan,
    Log,
    Exp,
    Abs,
}

#[derive(Debug, Clone, Copy)]
pub enum OpCode {
    LoadNil,
    LoadBool(bool),
    LoadSmallInt(i32),
    LoadConst(u16),

    GetLocal(u16),
    SetLocal(u16),
    GetGlobal(u16),
    SetGlobal(u16),
    GetField(u16),
    SetField(u16),

    // Register-fused 3-address & immediate superinstructions
    IncLocalImm {
        slot: u16,
        delta: i16,
    },
    LocalAddImm {
        slot: u16,
        imm: i16,
    },
    LocalSubImm {
        slot: u16,
        imm: i16,
    },
    AddLocalsToLocal {
        dst: u16,
        a: u16,
        b: u16,
    },
    SubLocalsToLocal {
        dst: u16,
        a: u16,
        b: u16,
    },
    MulLocalsToLocal {
        dst: u16,
        a: u16,
        b: u16,
    },
    ArrayGetLocal {
        arr_slot: u16,
        idx_slot: u16,
    },
    ArraySetLocal {
        arr_slot: u16,
        idx_slot: u16,
    },

    // Arithmetic & Bitwise
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
    Neg,
    Not,

    // Comparisons
    Eq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,

    // Control Flow
    Jump(u32),
    JumpIfFalse(u32),
    JumpIfTrue(u32),
    JumpIfLocalLtImm {
        slot: u16,
        imm: i16,
        target: u32,
    },
    JumpIfLocalGeImm {
        slot: u16,
        imm: i16,
        target: u32,
    },
    JumpIfLocalGeLocal {
        a_slot: u16,
        b_slot: u16,
        target: u32,
    },
    JumpIfLocalGtLocal {
        a_slot: u16,
        b_slot: u16,
        target: u32,
    },

    // Collections & OOP
    MakeArray(u16),
    MakeArrayFill,
    MakeRangeArray {
        inclusive: bool,
    },
    MakeHash(u16),
    ArrayPushLocal(u16),
    ArrayGet,
    ArraySet,
    NewObject {
        class_id: u16,
        argc: u8,
    },

    // Calls & Intrinsics
    CallDirect {
        func_id: u16,
        argc: u8,
    },
    CallMethod {
        method_sym: u16,
        argc: u8,
    },
    MathUnary(MathOp),
    ClockMonotonic,
    BuildString(u16),
    Sprintf(u8),
    Print {
        newline: bool,
        inspect: bool,
        argc: u8,
    },

    Dup,
    Pop,
    Return,
}

#[derive(Debug, Clone)]
pub struct FunctionProto {
    pub name: String,
    pub arity: u8,
    pub num_locals: u16,
    pub local_names: Vec<String>,
    pub constants: Vec<ConstVal>,
    pub code: Vec<OpCode>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MethodEntry {
    None,
    Func(u16),
    Getter(u16),
    Setter(u16),
}

#[derive(Debug, Clone)]
pub struct ClassDescriptor {
    pub name: String,
    pub field_names: Vec<String>,
    pub init_func_id: Option<u16>,
    /// Indexed directly by `method_sym` for O(1) inline `@ivar` getter/setter or `CallFrame` dispatch
    pub vtable: Vec<MethodEntry>,
}

#[derive(Debug, Clone)]
pub struct BytecodeModule {
    pub functions: Vec<FunctionProto>,
    pub main_func_id: u16,
    pub classes: Vec<ClassDescriptor>,
    pub class_names: Vec<String>,
    pub method_names: Vec<String>,
    pub global_names: Vec<String>,
}

impl BytecodeModule {
    pub fn disassemble(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "=== RubyRust NaN-Boxed Register/Stack Bytecode IR ({} functions, {} classes, {} globals) ===\n\n",
            self.functions.len(),
            self.classes.len(),
            self.global_names.len()
        ));

        for (fid, func) in self.functions.iter().enumerate() {
            out.push_str(&format!(
                "fn #{fid} {} (arity={}, locals={}):\n",
                func.name, func.arity, func.num_locals
            ));
            for (ip, op) in func.code.iter().enumerate() {
                out.push_str(&format!("  {:04}  {}\n", ip, self.format_op(func, op)));
            }
            out.push('\n');
        }
        out
    }

    fn format_op(&self, func: &FunctionProto, op: &OpCode) -> String {
        match op {
            OpCode::LoadNil => "LOAD_NIL".to_string(),
            OpCode::LoadBool(b) => format!("LOAD_BOOL       {}", b),
            OpCode::LoadSmallInt(i) => format!("LOAD_INT        {}", i),
            OpCode::LoadConst(idx) => {
                let c = &func.constants[*idx as usize];
                format!("LOAD_CONST      #{} ({:?})", idx, c)
            }
            OpCode::GetLocal(s) => format!(
                "GET_LOCAL       r{} ({})",
                s,
                func.local_names
                    .get(*s as usize)
                    .map(|n| n.as_str())
                    .unwrap_or("?")
            ),
            OpCode::SetLocal(s) => format!(
                "SET_LOCAL       r{} ({})",
                s,
                func.local_names
                    .get(*s as usize)
                    .map(|n| n.as_str())
                    .unwrap_or("?")
            ),
            OpCode::GetGlobal(g) => format!(
                "GET_GLOBAL      g{} ({})",
                g,
                self.global_names
                    .get(*g as usize)
                    .map(|n| n.as_str())
                    .unwrap_or("?")
            ),
            OpCode::SetGlobal(g) => format!(
                "SET_GLOBAL      g{} ({})",
                g,
                self.global_names
                    .get(*g as usize)
                    .map(|n| n.as_str())
                    .unwrap_or("?")
            ),
            OpCode::GetField(f) => format!("GET_FIELD       @slot[{}]", f),
            OpCode::SetField(f) => format!("SET_FIELD       @slot[{}]", f),
            OpCode::IncLocalImm { slot, delta } => {
                format!("INC_LOCAL_IMM   r{}, {:+}", slot, delta)
            }
            OpCode::LocalAddImm { slot, imm } => format!("LOCAL_ADD_IMM   r{}, {}", slot, imm),
            OpCode::LocalSubImm { slot, imm } => format!("LOCAL_SUB_IMM   r{}, {}", slot, imm),
            OpCode::AddLocalsToLocal { dst, a, b } => {
                format!("ADD_REG         r{} <- r{} + r{}", dst, a, b)
            }
            OpCode::SubLocalsToLocal { dst, a, b } => {
                format!("SUB_REG         r{} <- r{} - r{}", dst, a, b)
            }
            OpCode::MulLocalsToLocal { dst, a, b } => {
                format!("MUL_REG         r{} <- r{} * r{}", dst, a, b)
            }
            OpCode::ArrayGetLocal { arr_slot, idx_slot } => {
                format!("ARRAY_GET_LOC   r{}[r{}]", arr_slot, idx_slot)
            }
            OpCode::ArraySetLocal { arr_slot, idx_slot } => {
                format!("ARRAY_SET_LOC   r{}[r{}] <- pop", arr_slot, idx_slot)
            }
            OpCode::Jump(t) => format!("JUMP            -> {:04}", t),
            OpCode::JumpIfFalse(t) => format!("JUMP_IF_FALSE   -> {:04}", t),
            OpCode::JumpIfTrue(t) => format!("JUMP_IF_TRUE    -> {:04}", t),
            OpCode::JumpIfLocalLtImm { slot, imm, target } => {
                format!("JMP_LOC_LT_IMM  r{} < {} -> {:04}", slot, imm, target)
            }
            OpCode::JumpIfLocalGeImm { slot, imm, target } => {
                format!("JMP_LOC_GE_IMM  r{} >= {} -> {:04}", slot, imm, target)
            }
            OpCode::JumpIfLocalGeLocal {
                a_slot,
                b_slot,
                target,
            } => {
                format!(
                    "JMP_LOC_GE_LOC  r{} >= r{} -> {:04}",
                    a_slot, b_slot, target
                )
            }
            OpCode::JumpIfLocalGtLocal {
                a_slot,
                b_slot,
                target,
            } => {
                format!("JMP_LOC_GT_LOC  r{} > r{} -> {:04}", a_slot, b_slot, target)
            }
            OpCode::CallDirect { func_id, argc } => format!(
                "CALL_DIRECT     #{} ({}) argc={}",
                func_id,
                self.functions
                    .get(*func_id as usize)
                    .map(|f| f.name.as_str())
                    .unwrap_or("?"),
                argc
            ),
            OpCode::CallMethod { method_sym, argc } => format!(
                "CALL_METHOD     .{} argc={}",
                self.method_names
                    .get(*method_sym as usize)
                    .map(|s| s.as_str())
                    .unwrap_or("?"),
                argc
            ),
            OpCode::NewObject { class_id, argc } => format!(
                "NEW_OBJECT      {} argc={}",
                self.class_names
                    .get(*class_id as usize)
                    .map(|s| s.as_str())
                    .unwrap_or("?"),
                argc
            ),
            other => format!("{:?}", other),
        }
    }
}

impl fmt::Display for BytecodeModule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.disassemble())
    }
}
