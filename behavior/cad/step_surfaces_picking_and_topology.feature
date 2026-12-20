@cad @step @measurement
Feature: STEP Curved Surfaces, Filtered 3D Picking, Selection Expansion, Extended Measurement, Transforms, and Reload Warnings
  As a CNC Machinist
  I want curved and spherical STEP parts, multi-hole plates, and nested assemblies to import with exact dimensions, filtered 3D picking, selection expansion, extended measurements, and axis or mirror transforms to behave deterministically, and associative reloads to warn on missing loops or ambiguous faces
  So that complex CAD models can be inspected, oriented, selected, and kept associative across design revisions

  Scenario Outline: Importing a <asset> STEP model preserves curved surface geometry and bounding dimensions
    Given a <asset> file on disk with generated dimensions
    When I import the <asset>
    Then the imported <asset> model preserves its curved surface geometry and bounding dimensions within geometric tolerance

    Examples:
      | asset               |
      | freeform-curved-step|
      | spherical-dome-step |

  Scenario: Importing a STEP planar plate with multiple internal through-holes preserves every hole opening and part bounds
    Given a STEP planar plate file on disk containing multiple internal through-holes at generated positions
    When I import the multi-hole-plate-step
    Then the imported model bounds match the generated dimensions within geometric tolerance
    And every internal through-hole opening on the planar face is preserved as an uncovered inner loop

  Scenario: Importing a nested transformed STEP assembly resolves component placement hierarchy
    Given a nested STEP assembly file on disk with multi-level component placement transforms
    When I import the nested-transformed-step-assembly
    Then the imported model bounds match the generated dimensions within geometric tolerance
    And every nested assembly component resolves to its expected transformed location

  Scenario Outline: Filtering 3D part picking with <filter> selects the matching geometry kind and outward normal
    Given an imported STEP model containing parallel cylindrical bores with generated diameters and spacing
    When I pick with the <filter> 3D pick filter
    Then the <filter> 3D pick returns the matching geometry kind and outward surface normal

    Examples:
      | filter                 |
      | faces-only             |
      | edges-only             |
      | edge-loops             |
      | cylindrical-holes-only |

  Scenario Outline: Expanding a 3D selection by <rule> collects the expected connected features
    Given an imported STEP model with connected open edges, coplanar faces, matching-diameter holes, and coaxial stepped bores
    When I expand the 3D selection by <rule>
    Then the <rule> selection expansion collects the exact expected connected features on the part

    Examples:
      | rule                    |
      | open-edge-chain         |
      | coplanar-faces          |
      | matching-diameter-holes |
      | coaxial-bores           |

  Scenario Outline: Measuring <metric> reports the exact dimension and formatted copyable readout
    Given an imported STEP model containing parallel cylindrical bores and stepped coaxial bores with generated dimensions
    When I measure the target CAD geometry with the measurement tool
    Then the measurement tool reports the exact generated <metric> within tolerance
    And the measurement tool produces a formatted copyable readout matching the measured values

    Examples:
      | metric                    |
      | vertex-to-vertex-distance |
      | point-to-plane-distance   |
      | coaxial-bore-alignment    |

  Scenario Outline: Applying the <action> model transform preserves expected bounds and outward orientation
    Given a CAD model file saved on disk with generated dimensions
    When I apply the <action> model transform
    Then the <action> transformed model preserves its expected bounds and outward surface orientation

    Examples:
      | action                |
      | convert-y-up-to-z-up  |
      | mirror-across-yz-plane|

  Scenario Outline: Reloading a revised STEP model with <change> flags the affected operation as needing re-selection
    Given a project referencing an initial STEP model with operations bound to an edge loop and a planar face
    When I reload a revised STEP model with <change>
    Then associative CAD reload flags the <change> operation as needing re-selection with a diagnostic warning

    Examples:
      | change                 |
      | removed-edge-loop      |
      | ambiguous-face-rematch |

  Scenario: Importing a STEP stepped cylinder with a radial cutout window preserves cylindrical bounds and net surface area
    Given a STEP stepped cylinder file on disk containing a radial cutout window at generated dimensions
    When I import the stepped-holed-cylinder-step
    Then the imported model bounds match the generated dimensions within geometric tolerance
    And the stepped cylinder preserves its expected net cylindrical surface area and cutout opening

  Scenario: Importing a high-knot sculpted freeform B-spline STEP solid preserves bounds using bounded adaptive surface division
    Given a high-knot sculpted freeform B-spline STEP file on disk with generated dimensions
    When I import the high-knot-bspline-step
    Then the imported model bounds match the generated dimensions within geometric tolerance
    And the sculpted freeform STEP model preserves its non-planar NURBS surface area

  Scenario Outline: Applying <transform> to a featured STEP plate preserves expected bounds and outward surface orientation
    Given a featured STEP plate file on disk with cylindrical bores, corner fillets, and generated dimensions
    When I apply the <transform> transform to the featured STEP model
    Then the <transform> featured STEP model preserves its expected bounds and outward surface orientation

    Examples:
      | transform         |
      | fit-axis-scale    |
      | non-uniform-scale |
      | yz-mirror         |
