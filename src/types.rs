use crate::ast::*;
use std::collections::HashMap;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ty {
    Unknown,
    Void,
    Int,
    Float,
    Bool,
    Str,
    Array(Box<Ty>),
    Class(String),
    Dynamic,
}

impl Ty {
    pub fn unify(&self, other: &Ty) -> Ty {
        match (self, other) {
            (Ty::Unknown, t) | (t, Ty::Unknown) => t.clone(),
            (a, b) if a == b => a.clone(),
            (Ty::Array(ea), Ty::Array(eb)) => Ty::Array(Box::new(ea.unify(eb))),
            (Ty::Void, t) | (t, Ty::Void) if *t != Ty::Unknown => Ty::Dynamic,
            _ => Ty::Dynamic,
        }
    }

    pub fn finalize(&self) -> Ty {
        match self {
            Ty::Unknown => Ty::Dynamic,
            Ty::Array(inner) => Ty::Array(Box::new(inner.finalize())),
            other => other.clone(),
        }
    }

    pub fn finalize_ret(&self) -> Ty {
        match self {
            Ty::Unknown => Ty::Void,
            Ty::Array(inner) => Ty::Array(Box::new(inner.finalize())),
            other => other.clone(),
        }
    }
}

impl fmt::Display for Ty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Ty::Unknown => write!(f, "?"),
            Ty::Void => write!(f, "Nil"),
            Ty::Int => write!(f, "Int(i64)"),
            Ty::Float => write!(f, "Float(f64)"),
            Ty::Bool => write!(f, "Bool"),
            Ty::Str => write!(f, "String"),
            Ty::Array(inner) => write!(f, "Array<{}>", inner),
            Ty::Class(c) => write!(f, "{}", c),
            Ty::Dynamic => write!(f, "Dynamic"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FnSig {
    pub params: Vec<Ty>,
    pub locals: HashMap<String, Ty>,
    pub ret: Ty,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassSig {
    pub fields: HashMap<String, Ty>,
    pub methods: HashMap<String, FnSig>,
}

#[derive(Debug, Clone)]
pub struct TypeEnv {
    pub constants: HashMap<String, Ty>,
    pub top_locals: HashMap<String, Ty>,
    pub functions: HashMap<String, FnSig>,
    pub classes: HashMap<String, ClassSig>,
}

impl TypeEnv {
    pub fn infer(prog: &Program) -> Self {
        let mut env = TypeEnv {
            constants: HashMap::new(),
            top_locals: HashMap::new(),
            functions: HashMap::new(),
            classes: HashMap::new(),
        };

        for f in &prog.functions {
            let mut params = Vec::new();
            let mut locals = HashMap::new();
            for (pname, def_expr) in &f.params {
                let init_ty = def_expr
                    .as_ref()
                    .map(|e| literal_ty_hint(e))
                    .unwrap_or(Ty::Unknown);
                params.push(init_ty.clone());
                locals.insert(pname.clone(), init_ty);
            }
            env.functions.insert(
                f.name.clone(),
                FnSig {
                    params,
                    locals,
                    ret: Ty::Unknown,
                },
            );
        }

        for cls in &prog.classes {
            let mut fields = HashMap::new();
            for fld in &cls.fields {
                fields.insert(fld.clone(), Ty::Unknown);
            }
            let mut methods = HashMap::new();
            for m in &cls.methods {
                let mut params = Vec::new();
                let mut locals = HashMap::new();
                for (pname, def_expr) in &m.params {
                    let init_ty = def_expr
                        .as_ref()
                        .map(|e| literal_ty_hint(e))
                        .unwrap_or(Ty::Unknown);
                    params.push(init_ty.clone());
                    locals.insert(pname.clone(), init_ty);
                }
                methods.insert(
                    m.name.clone(),
                    FnSig {
                        params,
                        locals,
                        ret: if m.name == "initialize" || m.name.ends_with('=') {
                            Ty::Void
                        } else {
                            Ty::Unknown
                        },
                    },
                );
            }
            env.classes
                .insert(cls.name.clone(), ClassSig { fields, methods });
        }

        // Fixed-point whole-program type propagation
        for _pass in 0..16 {
            let snapshot_consts = env.constants.clone();
            let snapshot_top = env.top_locals.clone();
            let snapshot_fns = env.functions.clone();
            let snapshot_cls = env.classes.clone();

            // 1. Top-level statements
            {
                let mut scope = ScopeCtx {
                    current_class: None,
                    is_top_level: true,
                    locals: env.top_locals.clone(),
                    ret: Ty::Void,
                };
                infer_stmts(&prog.stmts, &mut scope, &mut env);
                env.top_locals = scope.locals;
            }

            // 2. Top-level functions
            for f in &prog.functions {
                let sig = env.functions.get(&f.name).unwrap().clone();
                let mut locals = sig.locals.clone();
                for (idx, (pname, _)) in f.params.iter().enumerate() {
                    let cur = locals.get(pname).cloned().unwrap_or(Ty::Unknown);
                    locals.insert(pname.clone(), cur.unify(&sig.params[idx]));
                }
                let mut scope = ScopeCtx {
                    current_class: None,
                    is_top_level: false,
                    locals,
                    ret: sig.ret.clone(),
                };
                infer_stmts(&f.body, &mut scope, &mut env);
                if let Some(target_sig) = env.functions.get_mut(&f.name) {
                    for (idx, (pname, _)) in f.params.iter().enumerate() {
                        if let Some(lt) = scope.locals.get(pname) {
                            target_sig.params[idx] = target_sig.params[idx].unify(lt);
                        }
                    }
                    target_sig.locals = scope.locals;
                    target_sig.ret = target_sig.ret.unify(&scope.ret);
                }
            }

            // 3. Classes & methods
            for cls in &prog.classes {
                for m in &cls.methods {
                    let sig = env
                        .classes
                        .get(&cls.name)
                        .unwrap()
                        .methods
                        .get(&m.name)
                        .unwrap()
                        .clone();
                    let mut locals = sig.locals.clone();
                    for (idx, (pname, _)) in m.params.iter().enumerate() {
                        let cur = locals.get(pname).cloned().unwrap_or(Ty::Unknown);
                        locals.insert(pname.clone(), cur.unify(&sig.params[idx]));
                    }
                    let mut scope = ScopeCtx {
                        current_class: Some(cls.name.clone()),
                        is_top_level: false,
                        locals,
                        ret: sig.ret.clone(),
                    };
                    infer_stmts(&m.body, &mut scope, &mut env);
                    if let Some(csig) = env.classes.get_mut(&cls.name) {
                        if let Some(msig) = csig.methods.get_mut(&m.name) {
                            for (idx, (pname, _)) in m.params.iter().enumerate() {
                                if let Some(lt) = scope.locals.get(pname) {
                                    msig.params[idx] = msig.params[idx].unify(lt);
                                }
                            }
                            msig.locals = scope.locals;
                            if m.name != "initialize" && !m.name.ends_with('=') {
                                msig.ret = msig.ret.unify(&scope.ret);
                            }
                        }
                    }
                }
            }

            if env.constants == snapshot_consts
                && env.top_locals == snapshot_top
                && env.functions == snapshot_fns
                && env.classes == snapshot_cls
            {
                break;
            }
        }

        // Finalize unresolved Unknown types
        for val in env.constants.values_mut() {
            *val = val.finalize();
        }
        for val in env.top_locals.values_mut() {
            *val = val.finalize();
        }
        for sig in env.functions.values_mut() {
            for p in &mut sig.params {
                *p = p.finalize();
            }
            for l in sig.locals.values_mut() {
                *l = l.finalize();
            }
            sig.ret = sig.ret.finalize_ret();
        }
        for csig in env.classes.values_mut() {
            for fld in csig.fields.values_mut() {
                *fld = fld.finalize();
            }
            for msig in csig.methods.values_mut() {
                for p in &mut msig.params {
                    *p = p.finalize();
                }
                for l in msig.locals.values_mut() {
                    *l = l.finalize();
                }
                msig.ret = msig.ret.finalize_ret();
            }
        }

        env
    }

    pub fn expr_ty(
        &self,
        expr: &Expr,
        locals: &HashMap<String, Ty>,
        current_class: Option<&str>,
    ) -> Ty {
        let mut clone_env = self.clone();
        let mut scope = ScopeCtx {
            current_class: current_class.map(|s| s.to_string()),
            is_top_level: false,
            locals: locals.clone(),
            ret: Ty::Void,
        };
        infer_expr(expr, &mut scope, &mut clone_env).finalize()
    }
}

struct ScopeCtx {
    current_class: Option<String>,
    is_top_level: bool,
    locals: HashMap<String, Ty>,
    ret: Ty,
}

fn literal_ty_hint(expr: &Expr) -> Ty {
    match expr {
        Expr::Int(_) => Ty::Int,
        Expr::Float(_) => Ty::Float,
        Expr::Bool(_) => Ty::Bool,
        Expr::Str(_) | Expr::Interp(_) => Ty::Str,
        Expr::Nil => Ty::Void,
        _ => Ty::Unknown,
    }
}

fn infer_stmts(stmts: &[Stmt], scope: &mut ScopeCtx, env: &mut TypeEnv) {
    for stmt in stmts {
        match stmt {
            Stmt::Assign { target, value } => {
                let vty = infer_expr(value, scope, env);
                match target {
                    AssignTarget::Var(name) => {
                        if scope.is_top_level && is_constant_name(name) {
                            let prev = env.constants.get(name).cloned().unwrap_or(Ty::Unknown);
                            env.constants.insert(name.clone(), prev.unify(&vty));
                        } else {
                            let prev = scope.locals.get(name).cloned().unwrap_or(Ty::Unknown);
                            scope.locals.insert(name.clone(), prev.unify(&vty));
                        }
                    }
                    AssignTarget::IVar(ivar) => {
                        if let Some(cname) = &scope.current_class {
                            if let Some(csig) = env.classes.get_mut(cname) {
                                let prev = csig.fields.get(ivar).cloned().unwrap_or(Ty::Unknown);
                                csig.fields.insert(ivar.clone(), prev.unify(&vty));
                            }
                        }
                    }
                    AssignTarget::Index { object, index } => {
                        let _ = infer_expr(index, scope, env);
                        let oty = infer_expr(object, scope, env);
                        if let Expr::Var(vname) = object.as_ref() {
                            let arr_ty = Ty::Array(Box::new(vty));
                            let merged = oty.unify(&arr_ty);
                            if scope.is_top_level && is_constant_name(vname) {
                                env.constants.insert(vname.clone(), merged);
                            } else {
                                scope.locals.insert(vname.clone(), merged);
                            }
                        }
                    }
                    AssignTarget::Field { object, field } => {
                        let oty = infer_expr(object, scope, env);
                        if let Ty::Class(cname) = oty {
                            let setter = format!("{}=", field);
                            if let Some(csig) = env.classes.get_mut(&cname) {
                                if let Some(msig) = csig.methods.get_mut(&setter) {
                                    if !msig.params.is_empty() {
                                        msig.params[0] = msig.params[0].unify(&vty);
                                    }
                                }
                                if let Some(fty) = csig.fields.get_mut(field) {
                                    *fty = fty.unify(&vty);
                                }
                            }
                        }
                    }
                }
            }
            Stmt::If {
                cond,
                then_body,
                elsif_branches,
                else_body,
            } => {
                let _ = infer_expr(cond, scope, env);
                infer_stmts(then_body, scope, env);
                for (ec, eb) in elsif_branches {
                    let _ = infer_expr(ec, scope, env);
                    infer_stmts(eb, scope, env);
                }
                infer_stmts(else_body, scope, env);
            }
            Stmt::While { cond, body } => {
                let _ = infer_expr(cond, scope, env);
                infer_stmts(body, scope, env);
            }
            Stmt::ForRange {
                var,
                start,
                end,
                body,
                ..
            } => {
                let sty = infer_expr(start, scope, env);
                let ety = infer_expr(end, scope, env);
                let iter_ty = sty.unify(&ety).unify(&Ty::Int);
                let prev = scope.locals.get(var).cloned().unwrap_or(Ty::Unknown);
                scope.locals.insert(var.clone(), prev.unify(&iter_ty));
                infer_stmts(body, scope, env);
            }
            Stmt::ForEach {
                var,
                collection,
                body,
            } => {
                let cty = infer_expr(collection, scope, env);
                let elem_ty = match cty {
                    Ty::Array(inner) => *inner,
                    Ty::Unknown => Ty::Unknown,
                    _ => Ty::Dynamic,
                };
                let prev = scope.locals.get(var).cloned().unwrap_or(Ty::Unknown);
                scope.locals.insert(var.clone(), prev.unify(&elem_ty));
                infer_stmts(body, scope, env);
            }
            Stmt::Return(Some(expr)) => {
                let rty = infer_expr(expr, scope, env);
                scope.ret = scope.ret.unify(&rty);
            }
            Stmt::Return(None) => {}
            Stmt::Break | Stmt::Next => {}
            Stmt::Expr(expr) => {
                let _ = infer_expr(expr, scope, env);
            }
        }
    }
}

fn infer_expr(expr: &Expr, scope: &mut ScopeCtx, env: &mut TypeEnv) -> Ty {
    match expr {
        Expr::Int(_) => Ty::Int,
        Expr::Float(_) => Ty::Float,
        Expr::Bool(_) => Ty::Bool,
        Expr::Nil => Ty::Void,
        Expr::Str(_) => Ty::Str,
        Expr::Interp(nodes) => {
            for n in nodes {
                if let InterpNode::Expr(e) = n {
                    let _ = infer_expr(e, scope, env);
                }
            }
            Ty::Str
        }
        Expr::Var(name) => {
            if is_constant_name(name) {
                env.constants.get(name).cloned().unwrap_or(Ty::Unknown)
            } else {
                scope.locals.get(name).cloned().unwrap_or(Ty::Unknown)
            }
        }
        Expr::IVar(ivar) => {
            if let Some(cname) = &scope.current_class {
                if let Some(csig) = env.classes.get(cname) {
                    return csig.fields.get(ivar).cloned().unwrap_or(Ty::Unknown);
                }
            }
            Ty::Dynamic
        }
        Expr::SelfRef => scope
            .current_class
            .as_ref()
            .map(|c| Ty::Class(c.clone()))
            .unwrap_or(Ty::Dynamic),
        Expr::ArrayLit(elems) => {
            let mut ety = Ty::Unknown;
            for e in elems {
                let t = infer_expr(e, scope, env);
                ety = ety.unify(&t);
            }
            Ty::Array(Box::new(ety))
        }
        Expr::ArrayFill { len, value } => {
            let _ = infer_expr(len, scope, env);
            let vty = infer_expr(value, scope, env);
            Ty::Array(Box::new(vty))
        }
        Expr::Unary { op, expr: inner } => {
            let ity = infer_expr(inner, scope, env);
            match op {
                UnOp::Neg => match ity {
                    Ty::Int => Ty::Int,
                    Ty::Float => Ty::Float,
                    Ty::Unknown => Ty::Unknown,
                    _ => Ty::Dynamic,
                },
                UnOp::Not => Ty::Bool,
            }
        }
        Expr::Binary { op, left, right } => {
            let lty = infer_expr(left, scope, env);
            let rty = infer_expr(right, scope, env);
            match op {
                BinOp::Eq | BinOp::NotEq | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    Ty::Bool
                }
                BinOp::And | BinOp::Or => {
                    if lty == Ty::Bool && rty == Ty::Bool {
                        Ty::Bool
                    } else {
                        lty.unify(&rty)
                    }
                }
                BinOp::Shl => match &lty {
                    Ty::Array(_) => {
                        if let Expr::Var(vname) = left.as_ref() {
                            let merged = lty.unify(&Ty::Array(Box::new(rty)));
                            scope.locals.insert(vname.clone(), merged.clone());
                            merged
                        } else {
                            lty
                        }
                    }
                    Ty::Int => Ty::Int,
                    Ty::Unknown => Ty::Unknown,
                    _ => Ty::Dynamic,
                },
                BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shr => Ty::Int,
                BinOp::Mod => {
                    // Ruby `"%.6f" % val` string formatting!
                    if lty == Ty::Str {
                        Ty::Str
                    } else if lty == Ty::Float || rty == Ty::Float {
                        Ty::Float
                    } else if lty == Ty::Int && rty == Ty::Int {
                        Ty::Int
                    } else if lty == Ty::Unknown || rty == Ty::Unknown {
                        Ty::Unknown
                    } else {
                        Ty::Dynamic
                    }
                }
                BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Pow => {
                    if *op == BinOp::Add && lty == Ty::Str && rty == Ty::Str {
                        return Ty::Str;
                    }
                    if *op == BinOp::Mul && lty == Ty::Str && rty == Ty::Int {
                        return Ty::Str;
                    }
                    match (&lty, &rty) {
                        (Ty::Int, Ty::Int) => Ty::Int,
                        (Ty::Float, Ty::Float) | (Ty::Int, Ty::Float) | (Ty::Float, Ty::Int) => {
                            Ty::Float
                        }
                        (Ty::Unknown, _) | (_, Ty::Unknown) => Ty::Unknown,
                        _ => Ty::Dynamic,
                    }
                }
            }
        }
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            let _ = infer_expr(cond, scope, env);
            let tty = infer_expr(then_expr, scope, env);
            let ety = infer_expr(else_expr, scope, env);
            tty.unify(&ety)
        }
        Expr::Index { object, index } => {
            let oty = infer_expr(object, scope, env);
            let _ = infer_expr(index, scope, env);
            match oty {
                Ty::Array(inner) => *inner,
                Ty::Str => Ty::Str,
                Ty::Unknown => Ty::Unknown,
                _ => Ty::Dynamic,
            }
        }
        Expr::Call { name, args } => {
            let arg_tys: Vec<Ty> = args.iter().map(|a| infer_expr(a, scope, env)).collect();
            match name.as_str() {
                "puts" | "print" | "p" => Ty::Void,
                "sprintf" | "format" => Ty::Str,
                _ => {
                    if let Some(sig) = env.functions.get_mut(name) {
                        for (i, aty) in arg_tys.iter().enumerate() {
                            if i < sig.params.len() {
                                sig.params[i] = sig.params[i].unify(aty);
                            }
                        }
                        sig.ret.clone()
                    } else if let Some(cname) = &scope.current_class {
                        if let Some(csig) = env.classes.get_mut(cname) {
                            if let Some(msig) = csig.methods.get_mut(name) {
                                for (i, aty) in arg_tys.iter().enumerate() {
                                    if i < msig.params.len() {
                                        msig.params[i] = msig.params[i].unify(aty);
                                    }
                                }
                                return msig.ret.clone();
                            }
                        }
                        Ty::Dynamic
                    } else {
                        Ty::Dynamic
                    }
                }
            }
        }
        Expr::MethodCall {
            receiver,
            method,
            args,
        } => {
            let arg_tys: Vec<Ty> = args.iter().map(|a| infer_expr(a, scope, env)).collect();

            // Check static class calls: `Math.sqrt(...)`, `Process.clock_gettime(...)`, `ClassName.new(...)`
            if let Expr::Var(cname) = receiver.as_ref() {
                if cname == "Math" {
                    return Ty::Float;
                }
                if cname == "Process" && method == "clock_gettime" {
                    return Ty::Float;
                }
                if method == "new" && env.classes.contains_key(cname) {
                    if let Some(csig) = env.classes.get_mut(cname) {
                        if let Some(init_sig) = csig.methods.get_mut("initialize") {
                            for (i, aty) in arg_tys.iter().enumerate() {
                                if i < init_sig.params.len() {
                                    init_sig.params[i] = init_sig.params[i].unify(aty);
                                }
                            }
                        }
                    }
                    return Ty::Class(cname.clone());
                }
            }

            let rty = infer_expr(receiver, scope, env);
            match (rty.clone(), method.as_str()) {
                (_, "to_i") => Ty::Int,
                (_, "to_f") => Ty::Float,
                (_, "to_s") => Ty::Str,
                (Ty::Int, "abs") => Ty::Int,
                (Ty::Float, "abs") | (Ty::Float, "sqrt") => Ty::Float,
                (Ty::Int, "even?") | (Ty::Int, "odd?") => Ty::Bool,
                (Ty::Array(_), "length") | (Ty::Array(_), "size") => Ty::Int,
                (Ty::Str, "length") | (Ty::Str, "size") => Ty::Int,
                (Ty::Array(_), "empty?") | (Ty::Str, "empty?") => Ty::Bool,
                (Ty::Array(_), "include?") | (Ty::Str, "include?") => Ty::Bool,
                (Ty::Str, "upcase") | (Ty::Str, "downcase") | (Ty::Str, "reverse") => Ty::Str,
                (Ty::Array(elem), "push") => {
                    if let Some(first_arg) = arg_tys.first() {
                        let merged_elem = elem.unify(first_arg);
                        let merged_arr = Ty::Array(Box::new(merged_elem));
                        if let Expr::Var(vname) = receiver.as_ref() {
                            if scope.is_top_level && is_constant_name(vname) {
                                env.constants.insert(vname.clone(), merged_arr.clone());
                            } else {
                                scope.locals.insert(vname.clone(), merged_arr.clone());
                            }
                        }
                        return merged_arr;
                    }
                    Ty::Array(elem)
                }
                (Ty::Array(elem), "pop") | (Ty::Array(elem), "min") | (Ty::Array(elem), "max") => {
                    *elem
                }
                (Ty::Array(elem), "sum") => match *elem {
                    Ty::Float => Ty::Float,
                    _ => Ty::Int,
                },
                (Ty::Array(elem), "reverse") => Ty::Array(elem),
                (Ty::Class(cname), mname) => {
                    if let Some(csig) = env.classes.get_mut(&cname) {
                        if let Some(msig) = csig.methods.get_mut(mname) {
                            for (i, aty) in arg_tys.iter().enumerate() {
                                if i < msig.params.len() {
                                    msig.params[i] = msig.params[i].unify(aty);
                                }
                            }
                            return msig.ret.clone();
                        }
                    }
                    Ty::Dynamic
                }
                (Ty::Unknown, _) => Ty::Unknown,
                _ => Ty::Dynamic,
            }
        }
    }
}
