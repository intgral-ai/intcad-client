# Platform #31 — private offline tolerance-contact witness

**Yes for the exact-real ARC and smooth analytic STEP BACK, using the recorded local trim sides.** A finite, oriented connection from a point on the archived exact crossing to the specified UV pair stays in those domains. Its paired gap is everywhere less than **\(7\times10^{-11}\) mm**, and both lifts stay within **\(1.4\times10^{-6}\) mm** of the archived endpoint and of the exact entry point. This is not an exact SSI continuation, a continuous native endpoint-banded lift, or a certificate of exact global pcurve winding.

## Operands and anchor

Use the sealed sibling `platform31-offline-ssi-branch.R0looY` (`RESULT.md`, `check.py`, `verify.log`) and the actual two operand nets and ARC trims from `platform31-ssi-operands.TZwqri/evidence/ssi-operands.raw`, SHA-256 `2ea10c51f9717eb9e5a2c93fb02d89ddbc5cdbe8538f5a728176b43683c0b07f`. Interpret all archived binary64 inputs as exact rationals. `terminal target` and `terminal snapped` give the same pair: BACK `(0x3fcffffffffffffe, 1)`, ARC `(umin,1)` with `umin=0x3fd316205085c40b` (hex bit patterns, not integers used as parameters). Write \(u_*\) for the target BACK-u, and \(E\) for the archived target XYZ.

Use the sealed definitions \(s=(u_A-u_{\min})/(u_{\max}-u_{\min})\), \(t=1-v_A\), \(A=(X,Y,Z)/W\), \(C_y=Y-o_yW\), \(C_z=Z-o_zW\), \(F=C_y^2+C_z^2-r^2W^2\). BACK's exact analytic image is the cylinder quarter patch; its axis is \(-X_{\rm world}\), height is \(h\), and its STEP sweep ends at positive relative \(y\), zero relative \(z\). For a smooth chart on that same image, put \(p=1-v_B\), and define \(R(p)=P_Z(p)/P_Y(p)\) from the centered YZ homogeneous polynomials of the archived inherited BACK \(u=0\) iso, exactly as in the sealed checker. The ratio is used only to **parameterize the analytic cylinder**, not to substitute the stored BACK spline for STEP positions. In particular, the choice to use the unbanded ratio gives \(R(0)=0\); it is not a claim about the resident native chart.

Set \(D=10^{-5}\) and let \(s_0\) be the unique positive root \(F(s_0,D)=0\). The signs at \(.43643D,.43645D\) are \(+,-\). Rational bisection gives \(s_0\in[4364365007436290987,4364365007436290988]10^{-24}\). Set \(u_0=(o_x-A_x(s_0,D))/h\) and define \(p_0\) uniquely by \(R(p_0)=C_z(s_0,D)/C_y(s_0,D)\). Cross-multiplied strict signs and monotonicity of \(R\) give \(10^{-5}<p_0<1.00001\times10^{-5}\); the ratio is in \([14142177048691160335,14142177048691160336]10^{-24}\). The interval for \(u_0\) is \([250001042481449711198938,250001042481449711198939]10^{-24}\); hence \(0<u_*<u_0<1\). This is an exact common point \(P=A(s_0,D)\), not an exactness claim about the logged floating UVs.

The sealed unique positive branch connects the archived prior section to \(D\) in both trims: \(D\) is above the larger of the two ARC-55 contacts and above the inherited endpoint-band cutoff. For orientation from the prior section to \(D\), take the fixed wedge \(s=.35t+\xi(.15t+10^{-14})\), \(0\le\xi\le1\), containing the positive root there. Rational Bernstein hulls give \(F_t>0\) there and the sealed proof gives \(F_s<0\); hence \(ds/dt>0\). For each direction vector \(k\) (archived prior `dxyz`, and negative archived target `dxyz`), both \(k\cdot (W\,\partial_i(X,Y,Z)-(X,Y,Z)\,\partial_i W)\), \(i=s,t\), have strictly negative upper hull bounds on that wedge for \(D\le t\le t_{\rm prior}\). Thus the branch direction towards decreasing \(t\) has positive projection on both.

## Witness and trim inequalities

Travel from \(t=D\) to \(t=0\), set \(\lambda=t/D\) and \(m=s_0/D\), and take

\[
(s,t)=(mt,t),\qquad (u_B,v_B)=(u_*+\lambda(u_0-u_*),\ 1-\lambda p_0).
\]

For BACK evaluate the smooth analytic lift, with \(q=R(\lambda p_0)\):

\[
B(t)=\left(o_x-hu_B,\ o_y+\frac{r}{\sqrt{1+q^2}},\ o_z+\frac{rq}{\sqrt{1+q^2}}\right).
\]

At \(D\) both lifts equal \(P\), because the positive-quadrant ratio and height uniquely identify a cylinder point there. At 0 they give exactly the specified UVs, not coincident world points. There is no extrapolation, coordinate clamp, or switch to the secondary exact in-face component.

- **BACK:** the archived operand has no face owner or additional face loop; the recorded natural and supplied trim in its UV chart is \([0,1]^2\), with `extend=false`. For the whole witness, \(u_B\in[u_*,u_0]\subset(0,1)\) and \(v_B\in[1-p_0,1]\). The actual bounded analytic STEP patch is respected: the height is \(hu_B\), \(0\le q\le R(p_0)\), and the sweep runs towards the 90° endpoint from the interior of the quarter patch, without wrapping.
- **ARC:** use the oriented archived loop `43,59,2,55` of face-use 12 (`Same`). Use 55 runs from the shared 2/55 corner downwards in \(v\), with interior on its right in the coordinate \(u\) (left of the directed curve in \((u,v)\)); oppositely traversed use 2 gives \(v\le1\). The other two uses lie at \(v=0\) and \(u=u_{\max}\). In the box \(0\le s\le10^{-4}\), \(0\le t\le D\), the first cubic of 55 is the only lower-\(u\) boundary. Write \((U(a),V(a))\) for its normalized \((s,t)\) coordinates, \(a\) the unit span parameter. In the archived first-span control polygon, the cubic Bernstein coefficients of \(.35V-U\) are exactly zero at index 0 and in \([4353210900,4353210901]\), \([6336618764,6336618765]\), \([9022842702,9022842703]\), respectively, times \(10^{-12}\) at indices 1–3. \(V(0)=U(0)=0\), \(V\) is strictly increasing, and \(V(10^{-4})>D\). So for each \(0<t\le D\) the unique wall satisfies \(U(V^{-1}(t))<.35t<mt\), with \(0<mt<10^{-4}\). At \(t=0\) the path lands at the exact shared use-2/use-55 corner. This is a continuous local in-domain check against the *actual* ARC pcurve, not only the SSI rectangle.

**Winding limit.** The archived curve trim intervals equal their end knots and the top-left 2/55 and bottom-left 55/43 junctions agree exactly in UV. The 43/59 junction on \(v=0\) has a \(2^{-53}\) gap in \(u\); the 59/2 junction on \(v=1\) has a \(3\,2^{-53}\) gap. Thus the four raw exact pcurve images are not a closed cycle. The local side above follows from the recorded directed incidence and the actual wall; equivalently on a horizontal section \(0<t\le D\) between the two walls, the left ray sees the single directed crossing of 55, and the right ray sees the single opposite crossing of 59. The same local side holds for a closure of the two remote joins confined to their neighborhoods. No closure was added here, and no exact global winding of those raw images or native winding/classifier behavior is asserted. If “admissible” requires an independently verified exact global winding of the raw curves, this archive does not establish it.

## Exact-real distance and sense bounds

Derivatives below are with respect to increasing \(t\) (travel is the reverse). The tabulated interval endpoints are decimal rationals rounded **outwards**, in units of \(10^{-15}\).

| Coordinate | ARC derivative | Smooth STEP BACK derivative |
|---|---:|---:|
| world X | \([-129621218324461,-129611247407795]\) | \([-129615193587661,-129615193587660]\) |
| world Y | \([-400051685,0]\) | \([-400009859,0]\) |
| world Z | \([28283960935721,28284747246335]\) | \([28284105550723,28284885472907]\) |

Reproduction of the enclosures using the sealed rational primitives: for a coordinate numerator \(N\), form \(D_i(N)=N_iW-NW_i\) before substituting \((s,t)=(mD\lambda,D\lambda)\). Bound the polynomial \(mD_s(N)+D_t(N)\) after this substitution by its tensor Bernstein hull on \([.43643,.43645]\times[0,1]\), then divide by the hull of \(W^2\). In this expression the outer \(m\) is independent of the substituted surface coordinate. For BACK, \(B'_x=-h(u_0-u_*)/D\), \(B'_z=rq'/(1+q^2)^{3/2}\), and \(B'_y=-qB'_z\). Bound \(R'=(P'_ZP_Y-P_ZP'_Y)/P_Y^2\) by the one-dimensional hulls on \([0,1.00001\times10^{-5}]\); multiply by \(p_0/D\). The square-root factor lies in \([(1+R(p_0)^2)^{-2},1]\), using the rational upper enclosure of \(R(p_0)\) for the lower bound. These computations use only exact polynomial/interval arithmetic.

Subtract the two derivative intervals componentwise (or use the unrounded hulls). An upper bound on the Euclidean norm of the difference derivative follows by squaring the maximum absolute value in each component and summing; multiplying by \(D\) gives **less than \(7\times10^{-11}\) mm**, since the gap is zero at \(D\). Applying the same norm bound to each derivative separately gives lengths below \(1.327\times10^{-6}\) mm for each lift. Therefore each stays within \(1.4\times10^{-6}\) mm of \(P\), of its own terminal surface point, and of \(E\) (each terminal surface point is within \(4\times10^{-16}\) mm of \(E\)). Distance from either lift to the other trimmed geometry is at most the paired gap, and distance to the exact in-domain crossing is at most distance to \(P\). All these local bounds are below the unchanged nominal \(4\times10^{-5}\) mm. The endpoint gap itself is nonzero, as proved in the sealed certificate.

Both lifts move strictly forward in world X and towards decreasing world Z. Rational dot-product upper bounds for the increasing-\(t\) derivatives against both orientation vectors used above are below \(-0.1326\) for both lifts. Thus there is no backtracking in the intended sense, including at the splice; a common tangent or \(C^1\) splice is not claimed.

## Representation limit

For the inherited-iso model of native endpoint banding, the very same UV path is continuous in the rectangle but cannot give a continuous native-model STEP lift. In that model \(p\le\tau=\text{binary64}(10^{-12})\) maps to \(q=0\), while the limit from \(p>\tau\) is \(q_c=R(\tau)>0\). Every continuous UV connection from \(p_0>\tau\) to \(p=0\) crosses the band; changing axial \(u_B\) cannot remove the jump in world Z. This obstruction concerns continuity, not the size of the gap: the difference between the banded and smooth lifts is bounded by \(r q_c\) (chord at angle \(\arctan q_c\)), less than \(3\times10^{-14}\) mm in the inherited model, so the same UV path still has a pointwise paired gap below \(7\times10^{-11}\) mm there using the unrounded gap bound \(6.109\times10^{-11}\) mm. The active resident polar net and any fallback regeneration were not recorded; no native continuity or binary64 evaluator accuracy is inferred.

The sealed checks and the added rational anchor/trim/derivative interval calculations were verified offline against the archived inputs. This is a fixture-specific existence witness, not an algorithm, prototype, design approval, or claim about closure, volume, or CI. No native runtime, builds, targets, installs, live source edits, pins, Docs changes, publication, or delegation.
