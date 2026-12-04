use crate::ast::*;
use crate::bytecode::*;
use std::collections::HashMap;

struct LoopCtx {
    continue_jumps: Vec<usize>,
    break_jumps: Vec<usize>,
}

struct FnBuilder {
    name: String,
    arity: u8,
    locals: Vec<String>,
    local_map: HashMap<String, u16>,
    constants: Vec<ConstVal>,
    code: Vec<OpCode>,
    current_class: Option<u16>,
    loop_stack: Vec<LoopCtx>,
    temp_counter: usize,
}

impl FnBuilder {
    fn new(name: String, arity: u8, current_class: Option<u16>) -> Self {
        Self {
            name,
            arity,
            locals: Vec::new(),
            local_map: HashMap::new(),
            constants: Vec::new(),
            code: Vec::new(),
            current_class,
            loop_stack: Vec::new(),
            temp_counter: 0,
        }
    }

    fn declare_local(&mut self, name: &str) -> u16 {
        if let Some(&slot) = self.local_map.get(name) {
            return slot;
        }
        let slot = self.locals.len() as u16;
        self.locals.push(name.to_string());
        self.local_map.insert(name.to_string(), slot);
        slot
    }

    fn fresh_temp_local(&mut self, prefix: &str) -> u16 {
        self.temp_counter += 1;
        let name = format!("__{}_{}", prefix, self.temp_counter);
        self.declare_local(&name)
    }

    fn resolve_local(&self, name: &str) -> Option<u16> {
        self.local_map.get(name).copied()
    }

    fn add_const(&mut self, c: ConstVal) -> u16 {
        let idx = self.constants.len() as u16;
        self.constants.push(c);
        idx
    }

    fn emit(&mut self, op: OpCode) -> usize {
        let idx = self.code.len();
        self.code.push(op);
        idx
    }

    fn finish(self) -> FunctionProto {
        FunctionProto {
            name: self.name,
            arity: self.arity,
            num_locals: self.locals.len() as u16,
            local_names: self.locals,
            constants: self.constants,
            code: self.code,
        }
    }
}

pub struct Compiler {
    functions: Vec<FunctionProto>,
    fn_ids: HashMap<String, u16>,
    fn_defs: HashMap<String, FunctionDef>,
    class_ids: HashMap<String, u16>,
    class_fields: Vec<HashMap<String, u16>>,
    class_field_names: Vec<Vec<String>>,
    class_names: Vec<String>,
    method_syms: HashMap<String, u16>,
    method_names: Vec<String>,
    global_ids: HashMap<String, u16>,
    global_names: Vec<String>,
}

impl Compiler {
    pub fn compile(prog: &Program) -> Result<BytecodeModule, String> {
        let mut c = Compiler {
            functions: Vec::new(),
            fn_ids: HashMap::new(),
            fn_defs: HashMap::new(),
            class_ids: HashMap::new(),
            class_fields: Vec::new(),
            class_field_names: Vec::new(),
            class_names: Vec::new(),
            method_syms: HashMap::new(),
            method_names: Vec::new(),
            global_ids: HashMap::new(),
            global_names: Vec::new(),
        };

        // 1. Pre-register top-level functions so mutual/self recursion resolves cleanly
        for (idx, f) in prog.functions.iter().enumerate() {
            c.fn_ids.insert(f.name.clone(), idx as u16);
            c.fn_defs.insert(f.name.clone(), f.clone());
            c.functions.push(FunctionProto {
                name: f.name.clone(),
                arity: f.params.len() as u8,
                num_locals: 0,
                local_names: vec![],
                constants: vec![],
                code: vec![],
            });
        }

        // 2. Pre-register classes, fields, and method symbols
        let mut class_method_fn_ids: Vec<Vec<(u16, u16, bool)>> = Vec::new();
        for (cidx, cls) in prog.classes.iter().enumerate() {
            let cid = cidx as u16;
            c.class_ids.insert(cls.name.clone(), cid);
            c.class_names.push(cls.name.clone());

            let mut fmap = HashMap::new();
            for (fidx, fname) in cls.fields.iter().enumerate() {
                fmap.insert(fname.clone(), fidx as u16);
            }
            c.class_fields.push(fmap);
            c.class_field_names.push(cls.fields.clone());

            let mut mlist = Vec::new();
            for m in &cls.methods {
                let msym = c.intern_method(&m.name);
                let fid = c.functions.len() as u16;
                c.functions.push(FunctionProto {
                    name: format!("{}#{}", cls.name, m.name),
                    arity: (m.params.len() + 1) as u8,
                    num_locals: 0,
                    local_names: vec![],
                    constants: vec![],
                    code: vec![],
                });
                mlist.push((msym, fid, m.name == "initialize"));
            }
            class_method_fn_ids.push(mlist);
        }

        // 3. Pre-register top-level constants as globals
        collect_constants_in_stmts(&prog.stmts, &mut c.global_ids, &mut c.global_names);

        // 4. Compile top-level functions
        for (idx, f) in prog.functions.iter().enumerate() {
            let mut fb = FnBuilder::new(f.name.clone(), f.params.len() as u8, None);
            for (pname, _) in &f.params {
                fb.declare_local(pname);
            }
            c.compile_stmts(&mut fb, &f.body, false)?;
            fb.emit(OpCode::LoadNil);
            fb.emit(OpCode::Return);
            c.functions[idx] = fb.finish();
        }

        // 5. Compile class methods
        for (cidx, cls) in prog.classes.iter().enumerate() {
            let cid = cidx as u16;
            for (midx, m) in cls.methods.iter().enumerate() {
                let (_msym, fid, _is_init) = class_method_fn_ids[cidx][midx];
                let mut fb = FnBuilder::new(
                    format!("{}#{}", cls.name, m.name),
                    (m.params.len() + 1) as u8,
                    Some(cid),
                );
                fb.declare_local("self");
                let mut param_slots = Vec::new();
                for (pname, _) in &m.params {
                    param_slots.push(fb.declare_local(pname));
                }
                for (pidx, (_pname, opt_def)) in m.params.iter().enumerate() {
                    if let Some(def_expr) = opt_def {
                        let pslot = param_slots[pidx];
                        fb.emit(OpCode::GetLocal(pslot));
                        fb.emit(OpCode::LoadNil);
                        fb.emit(OpCode::Eq);
                        let skip_j = fb.emit(OpCode::JumpIfFalse(0));
                        c.compile_expr(&mut fb, def_expr)?;
                        fb.emit(OpCode::SetLocal(pslot));
                        let after = fb.code.len() as u32;
                        fb.code[skip_j] = OpCode::JumpIfFalse(after);
                    }
                }
                c.compile_stmts(&mut fb, &m.body, false)?;
                if m.name == "initialize" {
                    fb.emit(OpCode::GetLocal(0)); // return self
                } else {
                    fb.emit(OpCode::LoadNil);
                }
                fb.emit(OpCode::Return);
                c.functions[fid as usize] = fb.finish();
            }
        }

        // 6. Compile `<main>` script body
        let main_func_id = c.functions.len() as u16;
        let mut main_fb = FnBuilder::new("<main>".to_string(), 0, None);
        c.compile_stmts(&mut main_fb, &prog.stmts, true)?;
        main_fb.emit(OpCode::LoadNil);
        main_fb.emit(OpCode::Return);
        c.functions.push(main_fb.finish());

        // 7. Build O(1) vtables for all classes (with inline @ivar getter/setter specialization)
        let total_methods = c.method_names.len();
        let mut classes = Vec::new();
        for (cidx, cls) in prog.classes.iter().enumerate() {
            let mut vtable = vec![MethodEntry::None; total_methods];
            let mut init_func_id = None;
            for (midx, &(msym, fid, is_init)) in class_method_fn_ids[cidx].iter().enumerate() {
                let m = &cls.methods[midx];
                let entry = detect_ivar_accessor(m, &c.class_fields[cidx])
                    .unwrap_or(MethodEntry::Func(fid));
                vtable[msym as usize] = entry;
                if is_init {
                    init_func_id = Some(fid);
                }
            }
            classes.push(ClassDescriptor {
                name: cls.name.clone(),
                field_names: c.class_field_names[cidx].clone(),
                init_func_id,
                vtable,
            });
        }

        Ok(BytecodeModule {
            functions: c.functions,
            main_func_id,
            classes,
            class_names: c.class_names,
            method_names: c.method_names,
            global_names: c.global_names,
        })
    }

    fn intern_method(&mut self, name: &str) -> u16 {
        if let Some(&sym) = self.method_syms.get(name) {
            return sym;
        }
        let sym = self.method_names.len() as u16;
        self.method_names.push(name.to_string());
        self.method_syms.insert(name.to_string(), sym);
        sym
    }

    fn intern_global(&mut self, name: &str) -> u16 {
        if let Some(&gid) = self.global_ids.get(name) {
            return gid;
        }
        let gid = self.global_names.len() as u16;
        self.global_names.push(name.to_string());
        self.global_ids.insert(name.to_string(), gid);
        gid
    }

    fn compile_stmts(
        &mut self,
        fb: &mut FnBuilder,
        stmts: &[Stmt],
        is_top_level: bool,
    ) -> Result<(), String> {
        for stmt in stmts {
            self.compile_stmt(fb, stmt, is_top_level)?;
        }
        Ok(())
    }

    fn compile_stmt(
        &mut self,
        fb: &mut FnBuilder,
        stmt: &Stmt,
        is_top_level: bool,
    ) -> Result<(), String> {
        match stmt {
            Stmt::Assign { target, value } => match target {
                AssignTarget::Var(name) => {
                    if is_top_level && is_constant_name(name) {
                        let gid = self.intern_global(name);
                        self.compile_expr(fb, value)?;
                        fb.emit(OpCode::SetGlobal(gid));
                    } else {
                        let slot = fb.declare_local(name);
                        // Peephole superinstructions: `x = x +- imm` and 3-address `dst = a (+|-|*) b`
                        if let Expr::Binary { op, left, right } = value {
                            if matches!(op, BinOp::Add | BinOp::Sub) {
                                if let (Expr::Var(lhs_name), Expr::Int(imm)) =
                                    (left.as_ref(), right.as_ref())
                                {
                                    if lhs_name == name {
                                        let signed = if *op == BinOp::Add { *imm } else { -*imm };
                                        if let Ok(delta) = i16::try_from(signed) {
                                            fb.emit(OpCode::IncLocalImm { slot, delta });
                                            return Ok(());
                                        }
                                    }
                                }
                            }
                            if let (Expr::Var(aname), Expr::Var(bname)) =
                                (left.as_ref(), right.as_ref())
                            {
                                if let (Some(a), Some(b)) =
                                    (fb.resolve_local(aname), fb.resolve_local(bname))
                                {
                                    match op {
                                        BinOp::Add => {
                                            fb.emit(OpCode::AddLocalsToLocal { dst: slot, a, b });
                                            return Ok(());
                                        }
                                        BinOp::Sub => {
                                            fb.emit(OpCode::SubLocalsToLocal { dst: slot, a, b });
                                            return Ok(());
                                        }
                                        BinOp::Mul => {
                                            fb.emit(OpCode::MulLocalsToLocal { dst: slot, a, b });
                                            return Ok(());
                                        }
                                        _ => {}
                                    }
                                }
                            }
                        }
                        self.compile_expr(fb, value)?;
                        fb.emit(OpCode::SetLocal(slot));
                    }
                }
                AssignTarget::IVar(ivar) => {
                    let cid = fb.current_class.ok_or_else(|| {
                        format!("Instance variable '@{}' used outside class", ivar)
                    })?;
                    let fslot = *self.class_fields[cid as usize]
                        .get(ivar)
                        .ok_or_else(|| format!("Unknown field '@{}'", ivar))?;
                    self.compile_expr(fb, value)?;
                    fb.emit(OpCode::SetField(fslot));
                }
                AssignTarget::Index { object, index } => {
                    if let (Expr::Var(aname), Expr::Var(iname)) = (object.as_ref(), index.as_ref())
                    {
                        if let (Some(arr_slot), Some(idx_slot)) =
                            (fb.resolve_local(aname), fb.resolve_local(iname))
                        {
                            self.compile_expr(fb, value)?;
                            fb.emit(OpCode::ArraySetLocal { arr_slot, idx_slot });
                            return Ok(());
                        }
                    }
                    self.compile_expr(fb, object)?;
                    self.compile_expr(fb, index)?;
                    self.compile_expr(fb, value)?;
                    fb.emit(OpCode::ArraySet);
                }
                AssignTarget::Field { object, field } => {
                    let setter_name = format!("{}=", field);
                    let msym = self.intern_method(&setter_name);
                    self.compile_expr(fb, object)?;
                    self.compile_expr(fb, value)?;
                    fb.emit(OpCode::CallMethod {
                        method_sym: msym,
                        argc: 1,
                    });
                    fb.emit(OpCode::Pop);
                }
            },

            Stmt::If {
                cond,
                then_body,
                elsif_branches,
                else_body,
            } => {
                let mut end_jumps = Vec::new();

                let mut false_jump = self.emit_cond_false_jump(fb, cond)?;

                self.compile_stmts(fb, then_body, is_top_level)?;
                if !elsif_branches.is_empty() || !else_body.is_empty() {
                    end_jumps.push(fb.emit(OpCode::Jump(0)));
                }

                for (econd, ebody) in elsif_branches {
                    let next_cond_ip = fb.code.len() as u32;
                    patch_cond_false_jump(fb, false_jump, next_cond_ip);

                    false_jump = self.emit_cond_false_jump(fb, econd)?;
                    self.compile_stmts(fb, ebody, is_top_level)?;
                    end_jumps.push(fb.emit(OpCode::Jump(0)));
                }

                let else_ip = fb.code.len() as u32;
                patch_cond_false_jump(fb, false_jump, else_ip);

                if !else_body.is_empty() {
                    self.compile_stmts(fb, else_body, is_top_level)?;
                }

                let end_ip = fb.code.len() as u32;
                for j in end_jumps {
                    fb.code[j] = OpCode::Jump(end_ip);
                }
            }

            Stmt::While { cond, body } => {
                let loop_start = fb.code.len() as u32;
                fb.loop_stack.push(LoopCtx {
                    continue_jumps: Vec::new(),
                    break_jumps: Vec::new(),
                });

                let exit_jump = self.emit_cond_false_jump(fb, cond)?;

                self.compile_stmts(fb, body, is_top_level)?;

                let lctx = fb.loop_stack.pop().unwrap();
                for cj in lctx.continue_jumps {
                    fb.code[cj] = OpCode::Jump(loop_start);
                }
                fb.emit(OpCode::Jump(loop_start));

                let exit_ip = fb.code.len() as u32;
                patch_cond_false_jump(fb, exit_jump, exit_ip);
                for bj in lctx.break_jumps {
                    fb.code[bj] = OpCode::Jump(exit_ip);
                }
            }

            Stmt::ForRange {
                var,
                start,
                end,
                inclusive,
                body,
            } => {
                let var_slot = fb.declare_local(var);
                let end_slot = fb.fresh_temp_local("range_end");

                self.compile_expr(fb, start)?;
                fb.emit(OpCode::SetLocal(var_slot));

                self.compile_expr(fb, end)?;
                if *inclusive {
                    fb.emit(OpCode::LoadSmallInt(1));
                    fb.emit(OpCode::Add);
                }
                fb.emit(OpCode::SetLocal(end_slot));

                let loop_header = fb.code.len() as u32;
                let guard_jump = fb.emit(OpCode::JumpIfLocalGeLocal {
                    a_slot: var_slot,
                    b_slot: end_slot,
                    target: 0,
                });

                fb.loop_stack.push(LoopCtx {
                    continue_jumps: Vec::new(),
                    break_jumps: Vec::new(),
                });

                self.compile_stmts(fb, body, is_top_level)?;

                let step_ip = fb.code.len() as u32;
                let lctx = fb.loop_stack.pop().unwrap();
                for cj in lctx.continue_jumps {
                    fb.code[cj] = OpCode::Jump(step_ip);
                }

                fb.emit(OpCode::IncLocalImm {
                    slot: var_slot,
                    delta: 1,
                });
                fb.emit(OpCode::Jump(loop_header));

                let exit_ip = fb.code.len() as u32;
                fb.code[guard_jump] = OpCode::JumpIfLocalGeLocal {
                    a_slot: var_slot,
                    b_slot: end_slot,
                    target: exit_ip,
                };
                for bj in lctx.break_jumps {
                    fb.code[bj] = OpCode::Jump(exit_ip);
                }
            }

            Stmt::ForEach {
                var,
                collection,
                body,
            } => {
                let coll_slot = fb.fresh_temp_local("each_coll");
                let idx_slot = fb.fresh_temp_local("each_idx");
                let len_slot = fb.fresh_temp_local("each_len");
                let var_slot = fb.declare_local(var);

                self.compile_expr(fb, collection)?;
                fb.emit(OpCode::SetLocal(coll_slot));

                fb.emit(OpCode::LoadSmallInt(0));
                fb.emit(OpCode::SetLocal(idx_slot));

                let len_sym = self.intern_method("length");
                fb.emit(OpCode::GetLocal(coll_slot));
                fb.emit(OpCode::CallMethod {
                    method_sym: len_sym,
                    argc: 0,
                });
                fb.emit(OpCode::SetLocal(len_slot));

                let loop_header = fb.code.len() as u32;
                let guard_jump = fb.emit(OpCode::JumpIfLocalGeLocal {
                    a_slot: idx_slot,
                    b_slot: len_slot,
                    target: 0,
                });

                fb.emit(OpCode::ArrayGetLocal {
                    arr_slot: coll_slot,
                    idx_slot,
                });
                fb.emit(OpCode::SetLocal(var_slot));

                fb.loop_stack.push(LoopCtx {
                    continue_jumps: Vec::new(),
                    break_jumps: Vec::new(),
                });

                self.compile_stmts(fb, body, is_top_level)?;

                let step_ip = fb.code.len() as u32;
                let lctx = fb.loop_stack.pop().unwrap();
                for cj in lctx.continue_jumps {
                    fb.code[cj] = OpCode::Jump(step_ip);
                }

                fb.emit(OpCode::IncLocalImm {
                    slot: idx_slot,
                    delta: 1,
                });
                fb.emit(OpCode::Jump(loop_header));

                let exit_ip = fb.code.len() as u32;
                fb.code[guard_jump] = OpCode::JumpIfLocalGeLocal {
                    a_slot: idx_slot,
                    b_slot: len_slot,
                    target: exit_ip,
                };
                for bj in lctx.break_jumps {
                    fb.code[bj] = OpCode::Jump(exit_ip);
                }
            }

            Stmt::Return(opt_expr) => {
                if let Some(e) = opt_expr {
                    self.compile_expr(fb, e)?;
                } else {
                    fb.emit(OpCode::LoadNil);
                }
                fb.emit(OpCode::Return);
            }

            Stmt::Break => {
                let j = fb.emit(OpCode::Jump(0));
                if let Some(lctx) = fb.loop_stack.last_mut() {
                    lctx.break_jumps.push(j);
                } else {
                    return Err("'break' used outside loop".to_string());
                }
            }

            Stmt::Next => {
                let j = fb.emit(OpCode::Jump(0));
                if let Some(lctx) = fb.loop_stack.last_mut() {
                    lctx.continue_jumps.push(j);
                } else {
                    return Err("'next' used outside loop".to_string());
                }
            }

            Stmt::Case { .. } => unreachable!("Stmt::Case is desugared in parser"),

            Stmt::Expr(expr) => {
                self.compile_expr(fb, expr)?;
                fb.emit(OpCode::Pop);
            }
        }
        Ok(())
    }

    fn compile_expr(&mut self, fb: &mut FnBuilder, expr: &Expr) -> Result<(), String> {
        match expr {
            Expr::Int(v) => {
                if let Ok(small) = i32::try_from(*v) {
                    fb.emit(OpCode::LoadSmallInt(small));
                } else {
                    let cidx = fb.add_const(ConstVal::Int(*v));
                    fb.emit(OpCode::LoadConst(cidx));
                }
            }
            Expr::Float(v) => {
                let cidx = fb.add_const(ConstVal::Float(*v));
                fb.emit(OpCode::LoadConst(cidx));
            }
            Expr::Bool(b) => {
                fb.emit(OpCode::LoadBool(*b));
            }
            Expr::Nil => {
                fb.emit(OpCode::LoadNil);
            }
            Expr::Str(s) => {
                let cidx = fb.add_const(ConstVal::Str(s.clone()));
                fb.emit(OpCode::LoadConst(cidx));
            }
            Expr::Interp(nodes) => {
                let count = nodes.len() as u16;
                for n in nodes {
                    match n {
                        InterpNode::Lit(s) => {
                            let cidx = fb.add_const(ConstVal::Str(s.clone()));
                            fb.emit(OpCode::LoadConst(cidx));
                        }
                        InterpNode::Expr(e) => {
                            self.compile_expr(fb, e)?;
                        }
                    }
                }
                fb.emit(OpCode::BuildString(count));
            }
            Expr::Var(name) => {
                if let Some(slot) = fb.resolve_local(name) {
                    fb.emit(OpCode::GetLocal(slot));
                } else if is_constant_name(name) {
                    let gid = self.intern_global(name);
                    fb.emit(OpCode::GetGlobal(gid));
                } else {
                    // Uninitialized Ruby local defaults to nil
                    let slot = fb.declare_local(name);
                    fb.emit(OpCode::GetLocal(slot));
                }
            }
            Expr::IVar(ivar) => {
                let cid = fb
                    .current_class
                    .ok_or_else(|| format!("Instance variable '@{}' used outside class", ivar))?;
                let fslot = *self.class_fields[cid as usize]
                    .get(ivar)
                    .ok_or_else(|| format!("Unknown field '@{}'", ivar))?;
                fb.emit(OpCode::GetField(fslot));
            }
            Expr::SelfRef => {
                fb.emit(OpCode::GetLocal(0));
            }
            Expr::ArrayLit(elems) => {
                for e in elems {
                    self.compile_expr(fb, e)?;
                }
                fb.emit(OpCode::MakeArray(elems.len() as u16));
            }
            Expr::ArrayFill { len, value } => {
                self.compile_expr(fb, len)?;
                self.compile_expr(fb, value)?;
                fb.emit(OpCode::MakeArrayFill);
            }
            Expr::RangeToArray {
                start,
                end,
                inclusive,
            } => {
                self.compile_expr(fb, start)?;
                self.compile_expr(fb, end)?;
                fb.emit(OpCode::MakeRangeArray {
                    inclusive: *inclusive,
                });
            }
            Expr::HashLit(entries) => {
                for (k, v) in entries {
                    self.compile_expr(fb, k)?;
                    self.compile_expr(fb, v)?;
                }
                fb.emit(OpCode::MakeHash(entries.len() as u16));
            }
            Expr::Unary { op, expr: inner } => {
                self.compile_expr(fb, inner)?;
                match op {
                    UnOp::Neg => {
                        fb.emit(OpCode::Neg);
                    }
                    UnOp::Not => {
                        fb.emit(OpCode::Not);
                    }
                }
            }
            Expr::Binary { op, left, right } => {
                // Short-circuit logical operators
                if *op == BinOp::And {
                    self.compile_expr(fb, left)?;
                    fb.emit(OpCode::Dup);
                    let j = fb.emit(OpCode::JumpIfFalse(0));
                    fb.emit(OpCode::Pop);
                    self.compile_expr(fb, right)?;
                    let end_ip = fb.code.len() as u32;
                    fb.code[j] = OpCode::JumpIfFalse(end_ip);
                    return Ok(());
                }
                if *op == BinOp::Or {
                    self.compile_expr(fb, left)?;
                    fb.emit(OpCode::Dup);
                    let j = fb.emit(OpCode::JumpIfTrue(0));
                    fb.emit(OpCode::Pop);
                    self.compile_expr(fb, right)?;
                    let end_ip = fb.code.len() as u32;
                    fb.code[j] = OpCode::JumpIfTrue(end_ip);
                    return Ok(());
                }

                // Superinstruction: `local + imm` / `local - imm`
                if matches!(op, BinOp::Add | BinOp::Sub) {
                    if let (Expr::Var(vname), Expr::Int(imm)) = (left.as_ref(), right.as_ref()) {
                        if let Some(slot) = fb.resolve_local(vname) {
                            if let Ok(imm16) = i16::try_from(*imm) {
                                if *op == BinOp::Add {
                                    fb.emit(OpCode::LocalAddImm { slot, imm: imm16 });
                                } else {
                                    fb.emit(OpCode::LocalSubImm { slot, imm: imm16 });
                                }
                                return Ok(());
                            }
                        }
                    }
                }

                self.compile_expr(fb, left)?;
                self.compile_expr(fb, right)?;
                let bin_opcode = match op {
                    BinOp::Add => OpCode::Add,
                    BinOp::Sub => OpCode::Sub,
                    BinOp::Mul => OpCode::Mul,
                    BinOp::Div => OpCode::Div,
                    BinOp::Mod => OpCode::Mod,
                    BinOp::Pow => OpCode::Pow,
                    BinOp::BitAnd => OpCode::BitAnd,
                    BinOp::BitOr => OpCode::BitOr,
                    BinOp::BitXor => OpCode::BitXor,
                    BinOp::Shl => OpCode::Shl,
                    BinOp::Shr => OpCode::Shr,
                    BinOp::Eq => OpCode::Eq,
                    BinOp::NotEq => OpCode::NotEq,
                    BinOp::Lt => OpCode::Lt,
                    BinOp::Le => OpCode::Le,
                    BinOp::Gt => OpCode::Gt,
                    BinOp::Ge => OpCode::Ge,
                    BinOp::And | BinOp::Or => unreachable!(),
                };
                fb.emit(bin_opcode);
            }
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
            } => {
                self.compile_expr(fb, cond)?;
                let false_jump = fb.emit(OpCode::JumpIfFalse(0));
                self.compile_expr(fb, then_expr)?;
                let end_jump = fb.emit(OpCode::Jump(0));
                let else_ip = fb.code.len() as u32;
                fb.code[false_jump] = OpCode::JumpIfFalse(else_ip);
                self.compile_expr(fb, else_expr)?;
                let end_ip = fb.code.len() as u32;
                fb.code[end_jump] = OpCode::Jump(end_ip);
            }
            Expr::Index { object, index } => {
                if let (Expr::Var(aname), Expr::Var(iname)) = (object.as_ref(), index.as_ref()) {
                    if let (Some(arr_slot), Some(idx_slot)) =
                        (fb.resolve_local(aname), fb.resolve_local(iname))
                    {
                        fb.emit(OpCode::ArrayGetLocal { arr_slot, idx_slot });
                        return Ok(());
                    }
                }
                self.compile_expr(fb, object)?;
                self.compile_expr(fb, index)?;
                fb.emit(OpCode::ArrayGet);
            }
            Expr::Call { name, args } => match name.as_str() {
                "puts" | "print" => {
                    for a in args {
                        self.compile_expr(fb, a)?;
                    }
                    fb.emit(OpCode::Print {
                        newline: name != "print",
                        inspect: false,
                        argc: args.len() as u8,
                    });
                    fb.emit(OpCode::LoadNil);
                }
                "p" => match args.len() {
                    0 => {
                        fb.emit(OpCode::LoadNil);
                    }
                    1 => {
                        self.compile_expr(fb, &args[0])?;
                        fb.emit(OpCode::Dup);
                        fb.emit(OpCode::Print {
                            newline: true,
                            inspect: true,
                            argc: 1,
                        });
                    }
                    n => {
                        let mut slots = Vec::with_capacity(n);
                        for a in args {
                            let s = fb.fresh_temp_local("p_arg");
                            self.compile_expr(fb, a)?;
                            fb.emit(OpCode::SetLocal(s));
                            slots.push(s);
                        }
                        for &s in &slots {
                            fb.emit(OpCode::GetLocal(s));
                        }
                        fb.emit(OpCode::Print {
                            newline: true,
                            inspect: true,
                            argc: n as u8,
                        });
                        for &s in &slots {
                            fb.emit(OpCode::GetLocal(s));
                        }
                        fb.emit(OpCode::MakeArray(n as u16));
                    }
                },
                "sprintf" | "format" => {
                    if args.is_empty() {
                        return Err("sprintf expects at least 1 argument".to_string());
                    }
                    for a in args {
                        self.compile_expr(fb, a)?;
                    }
                    fb.emit(OpCode::Sprintf((args.len() - 1) as u8));
                }
                _ => {
                    if let Some(&fid) = self.fn_ids.get(name) {
                        let fdef = self.fn_defs.get(name).unwrap().clone();
                        for a in args {
                            self.compile_expr(fb, a)?;
                        }
                        // Fill trailing default parameter expressions if omitted
                        if args.len() < fdef.params.len() {
                            for i in args.len()..fdef.params.len() {
                                if let Some(def_expr) = &fdef.params[i].1 {
                                    self.compile_expr(fb, def_expr)?;
                                } else {
                                    return Err(format!(
                                        "Function '{}' expects {} arguments, got {}",
                                        name,
                                        fdef.params.len(),
                                        args.len()
                                    ));
                                }
                            }
                        }
                        fb.emit(OpCode::CallDirect {
                            func_id: fid,
                            argc: fdef.params.len() as u8,
                        });
                    } else if fb.current_class.is_some() {
                        // Implicit `self.method(args)` inside class
                        let msym = self.intern_method(name);
                        fb.emit(OpCode::GetLocal(0));
                        for a in args {
                            self.compile_expr(fb, a)?;
                        }
                        fb.emit(OpCode::CallMethod {
                            method_sym: msym,
                            argc: args.len() as u8,
                        });
                    } else {
                        return Err(format!("Undefined function or variable '{}'", name));
                    }
                }
            },
            Expr::MethodCall {
                receiver,
                method,
                args,
            } => {
                // Static intrinsic calls: `Math.sqrt(x)`, `Process.clock_gettime(...)`, `Class.new(...)`
                if let Expr::Var(ns) = receiver.as_ref() {
                    if ns == "Math" && args.len() == 1 {
                        let mop = match method.as_str() {
                            "sqrt" => Some(MathOp::Sqrt),
                            "sin" => Some(MathOp::Sin),
                            "cos" => Some(MathOp::Cos),
                            "tan" => Some(MathOp::Tan),
                            "log" => Some(MathOp::Log),
                            "exp" => Some(MathOp::Exp),
                            "abs" => Some(MathOp::Abs),
                            _ => None,
                        };
                        if let Some(op) = mop {
                            self.compile_expr(fb, &args[0])?;
                            fb.emit(OpCode::MathUnary(op));
                            return Ok(());
                        }
                    }
                    if ns == "Process" && method == "clock_gettime" {
                        for a in args {
                            self.compile_expr(fb, a)?;
                            fb.emit(OpCode::Pop);
                        }
                        fb.emit(OpCode::ClockMonotonic);
                        return Ok(());
                    }
                    if method == "new" {
                        if let Some(&cid) = self.class_ids.get(ns) {
                            for a in args {
                                self.compile_expr(fb, a)?;
                            }
                            fb.emit(OpCode::NewObject {
                                class_id: cid,
                                argc: args.len() as u8,
                            });
                            return Ok(());
                        }
                    }
                }

                let msym = self.intern_method(method);
                self.compile_expr(fb, receiver)?;
                for a in args {
                    self.compile_expr(fb, a)?;
                }
                fb.emit(OpCode::CallMethod {
                    method_sym: msym,
                    argc: args.len() as u8,
                });
            }
            Expr::BlockCall {
                receiver,
                method,
                param,
                body,
                value,
            } => {
                self.compile_block_call(fb, receiver, method, param, body, value)?;
            }
        }
        Ok(())
    }

    fn compile_block_call(
        &mut self,
        fb: &mut FnBuilder,
        receiver: &Expr,
        method: &str,
        param: &str,
        body: &[Stmt],
        value: &Expr,
    ) -> Result<(), String> {
        let acc_slot = fb.fresh_temp_local("blk_acc");
        match method {
            "map" | "select" | "reject" => {
                fb.emit(OpCode::MakeArray(0));
                fb.emit(OpCode::SetLocal(acc_slot));
            }
            "count" => {
                fb.emit(OpCode::LoadSmallInt(0));
                fb.emit(OpCode::SetLocal(acc_slot));
            }
            "any?" => {
                fb.emit(OpCode::LoadBool(false));
                fb.emit(OpCode::SetLocal(acc_slot));
            }
            "all?" => {
                fb.emit(OpCode::LoadBool(true));
                fb.emit(OpCode::SetLocal(acc_slot));
            }
            other => {
                return Err(format!("Unsupported block method '{}'", other));
            }
        }

        let param_slot = fb.declare_local(param);
        let mut early_exit_jumps: Vec<usize> = Vec::new();

        if let Expr::RangeToArray {
            start,
            end,
            inclusive,
        } = receiver
        {
            let end_slot = fb.fresh_temp_local("blk_rng_end");
            self.compile_expr(fb, start)?;
            fb.emit(OpCode::SetLocal(param_slot));

            self.compile_expr(fb, end)?;
            if *inclusive {
                fb.emit(OpCode::LoadSmallInt(1));
                fb.emit(OpCode::Add);
            }
            fb.emit(OpCode::SetLocal(end_slot));

            let loop_header = fb.code.len() as u32;
            let guard_jump = fb.emit(OpCode::JumpIfLocalGeLocal {
                a_slot: param_slot,
                b_slot: end_slot,
                target: 0,
            });

            fb.loop_stack.push(LoopCtx {
                continue_jumps: Vec::new(),
                break_jumps: Vec::new(),
            });

            self.compile_stmts(fb, body, false)?;
            self.emit_block_iter_action(
                fb,
                method,
                acc_slot,
                param_slot,
                value,
                &mut early_exit_jumps,
            )?;

            let step_ip = fb.code.len() as u32;
            let lctx = fb.loop_stack.pop().unwrap();
            for cj in lctx.continue_jumps {
                fb.code[cj] = OpCode::Jump(step_ip);
            }

            fb.emit(OpCode::IncLocalImm {
                slot: param_slot,
                delta: 1,
            });
            fb.emit(OpCode::Jump(loop_header));

            let exit_ip = fb.code.len() as u32;
            fb.code[guard_jump] = OpCode::JumpIfLocalGeLocal {
                a_slot: param_slot,
                b_slot: end_slot,
                target: exit_ip,
            };
            for bj in lctx.break_jumps {
                fb.code[bj] = OpCode::Jump(exit_ip);
            }
            for ej in early_exit_jumps {
                fb.code[ej] = OpCode::Jump(exit_ip);
            }
        } else {
            let coll_slot = fb.fresh_temp_local("blk_coll");
            let idx_slot = fb.fresh_temp_local("blk_idx");
            let len_slot = fb.fresh_temp_local("blk_len");

            self.compile_expr(fb, receiver)?;
            fb.emit(OpCode::SetLocal(coll_slot));

            fb.emit(OpCode::LoadSmallInt(0));
            fb.emit(OpCode::SetLocal(idx_slot));

            let len_sym = self.intern_method("length");
            fb.emit(OpCode::GetLocal(coll_slot));
            fb.emit(OpCode::CallMethod {
                method_sym: len_sym,
                argc: 0,
            });
            fb.emit(OpCode::SetLocal(len_slot));

            let loop_header = fb.code.len() as u32;
            let guard_jump = fb.emit(OpCode::JumpIfLocalGeLocal {
                a_slot: idx_slot,
                b_slot: len_slot,
                target: 0,
            });

            fb.emit(OpCode::ArrayGetLocal {
                arr_slot: coll_slot,
                idx_slot,
            });
            fb.emit(OpCode::SetLocal(param_slot));

            fb.loop_stack.push(LoopCtx {
                continue_jumps: Vec::new(),
                break_jumps: Vec::new(),
            });

            self.compile_stmts(fb, body, false)?;
            self.emit_block_iter_action(
                fb,
                method,
                acc_slot,
                param_slot,
                value,
                &mut early_exit_jumps,
            )?;

            let step_ip = fb.code.len() as u32;
            let lctx = fb.loop_stack.pop().unwrap();
            for cj in lctx.continue_jumps {
                fb.code[cj] = OpCode::Jump(step_ip);
            }

            fb.emit(OpCode::IncLocalImm {
                slot: idx_slot,
                delta: 1,
            });
            fb.emit(OpCode::Jump(loop_header));

            let exit_ip = fb.code.len() as u32;
            fb.code[guard_jump] = OpCode::JumpIfLocalGeLocal {
                a_slot: idx_slot,
                b_slot: len_slot,
                target: exit_ip,
            };
            for bj in lctx.break_jumps {
                fb.code[bj] = OpCode::Jump(exit_ip);
            }
            for ej in early_exit_jumps {
                fb.code[ej] = OpCode::Jump(exit_ip);
            }
        }

        fb.emit(OpCode::GetLocal(acc_slot));
        Ok(())
    }

    fn emit_block_iter_action(
        &mut self,
        fb: &mut FnBuilder,
        method: &str,
        acc_slot: u16,
        param_slot: u16,
        value: &Expr,
        early_exit_jumps: &mut Vec<usize>,
    ) -> Result<(), String> {
        match method {
            "map" => {
                self.compile_expr(fb, value)?;
                fb.emit(OpCode::ArrayPushLocal(acc_slot));
            }
            "select" => {
                let skip = self.emit_cond_false_jump(fb, value)?;
                fb.emit(OpCode::GetLocal(param_slot));
                fb.emit(OpCode::ArrayPushLocal(acc_slot));
                let after = fb.code.len() as u32;
                patch_cond_false_jump(fb, skip, after);
            }
            "reject" => {
                self.compile_expr(fb, value)?;
                let skip = fb.emit(OpCode::JumpIfTrue(0));
                fb.emit(OpCode::GetLocal(param_slot));
                fb.emit(OpCode::ArrayPushLocal(acc_slot));
                let after = fb.code.len() as u32;
                fb.code[skip] = OpCode::JumpIfTrue(after);
            }
            "count" => {
                let skip = self.emit_cond_false_jump(fb, value)?;
                fb.emit(OpCode::IncLocalImm {
                    slot: acc_slot,
                    delta: 1,
                });
                let after = fb.code.len() as u32;
                patch_cond_false_jump(fb, skip, after);
            }
            "any?" => {
                let skip = self.emit_cond_false_jump(fb, value)?;
                fb.emit(OpCode::LoadBool(true));
                fb.emit(OpCode::SetLocal(acc_slot));
                early_exit_jumps.push(fb.emit(OpCode::Jump(0)));
                let after = fb.code.len() as u32;
                patch_cond_false_jump(fb, skip, after);
            }
            "all?" => {
                self.compile_expr(fb, value)?;
                let keep_going = fb.emit(OpCode::JumpIfTrue(0));
                fb.emit(OpCode::LoadBool(false));
                fb.emit(OpCode::SetLocal(acc_slot));
                early_exit_jumps.push(fb.emit(OpCode::Jump(0)));
                let after = fb.code.len() as u32;
                fb.code[keep_going] = OpCode::JumpIfTrue(after);
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    fn emit_cond_false_jump(&mut self, fb: &mut FnBuilder, cond: &Expr) -> Result<usize, String> {
        if let Expr::Binary { op, left, right } = cond {
            if *op == BinOp::Lt {
                if let (Expr::Var(lname), Expr::Int(imm)) = (left.as_ref(), right.as_ref()) {
                    if let (Some(slot), Ok(imm16)) = (fb.resolve_local(lname), i16::try_from(*imm))
                    {
                        return Ok(fb.emit(OpCode::JumpIfLocalGeImm {
                            slot,
                            imm: imm16,
                            target: 0,
                        }));
                    }
                }
                if let (Expr::Var(aname), Expr::Var(bname)) = (left.as_ref(), right.as_ref()) {
                    if let (Some(a_slot), Some(b_slot)) =
                        (fb.resolve_local(aname), fb.resolve_local(bname))
                    {
                        return Ok(fb.emit(OpCode::JumpIfLocalGeLocal {
                            a_slot,
                            b_slot,
                            target: 0,
                        }));
                    }
                }
            } else if *op == BinOp::Le {
                if let (Expr::Var(aname), Expr::Var(bname)) = (left.as_ref(), right.as_ref()) {
                    if let (Some(a_slot), Some(b_slot)) =
                        (fb.resolve_local(aname), fb.resolve_local(bname))
                    {
                        return Ok(fb.emit(OpCode::JumpIfLocalGtLocal {
                            a_slot,
                            b_slot,
                            target: 0,
                        }));
                    }
                }
            } else if *op == BinOp::Ge {
                if let (Expr::Var(lname), Expr::Int(imm)) = (left.as_ref(), right.as_ref()) {
                    if let (Some(slot), Ok(imm16)) = (fb.resolve_local(lname), i16::try_from(*imm))
                    {
                        return Ok(fb.emit(OpCode::JumpIfLocalLtImm {
                            slot,
                            imm: imm16,
                            target: 0,
                        }));
                    }
                }
            }
        }
        self.compile_expr(fb, cond)?;
        Ok(fb.emit(OpCode::JumpIfFalse(0)))
    }
}

fn detect_ivar_accessor(m: &FunctionDef, field_map: &HashMap<String, u16>) -> Option<MethodEntry> {
    if m.name == "initialize" {
        return None;
    }
    if m.params.is_empty() {
        if let [Stmt::Return(Some(Expr::IVar(ivar)))] = m.body.as_slice() {
            if let Some(&fslot) = field_map.get(ivar) {
                return Some(MethodEntry::Getter(fslot));
            }
        }
    } else if m.params.len() == 1 && m.params[0].1.is_none() && m.name.ends_with('=') {
        let pname = &m.params[0].0;
        match m.body.as_slice() {
            [Stmt::Assign {
                target: AssignTarget::IVar(ivar),
                value: Expr::Var(v),
            }] if v == pname => {
                if let Some(&fslot) = field_map.get(ivar) {
                    return Some(MethodEntry::Setter(fslot));
                }
            }
            [Stmt::Assign {
                target: AssignTarget::IVar(ivar),
                value: Expr::Var(v),
            }, Stmt::Return(Some(Expr::Var(v2)))]
                if v == pname && v2 == pname =>
            {
                if let Some(&fslot) = field_map.get(ivar) {
                    return Some(MethodEntry::Setter(fslot));
                }
            }
            _ => {}
        }
    }
    None
}

fn patch_cond_false_jump(fb: &mut FnBuilder, jump_idx: usize, target: u32) {
    match &mut fb.code[jump_idx] {
        OpCode::JumpIfFalse(t) => *t = target,
        OpCode::JumpIfLocalGeImm { target: t, .. } => *t = target,
        OpCode::JumpIfLocalLtImm { target: t, .. } => *t = target,
        OpCode::JumpIfLocalGeLocal { target: t, .. } => *t = target,
        OpCode::JumpIfLocalGtLocal { target: t, .. } => *t = target,
        _ => unreachable!(),
    }
}

fn collect_constants_in_stmts(
    stmts: &[Stmt],
    ids: &mut HashMap<String, u16>,
    names: &mut Vec<String>,
) {
    for stmt in stmts {
        if let Stmt::Assign {
            target: AssignTarget::Var(name),
            ..
        } = stmt
        {
            if is_constant_name(name) && !ids.contains_key(name) {
                let id = names.len() as u16;
                names.push(name.clone());
                ids.insert(name.clone(), id);
            }
        }
    }
}
