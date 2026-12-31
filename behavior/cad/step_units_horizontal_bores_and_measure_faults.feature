@cad @measurement
Feature: STEP Length Units, Rich B-Rep Topology, Horizontal-Bore STL Extraction, and Extended CAD Measurement Faults
  As a CNC Machinist
  I want STEP files in centimeters, meters, and inches to import at exact millimeter dimensions, complex B-Rep solids and horizontal-bore STL meshes to expose selectable features, extended entity measurements and model transforms to compute exact geometry, and invalid measurement targets to report explicit errors
  So that every CAD asset can be inspected, measured, and oriented reliably before programming operations

  Scenario Outline: STEP import with <unit> length units converts dimensions into canonical millimeters
    Given a parametric STEP box authored in <unit> units
    When I import the <unit> STEP file
    Then the imported <unit> STEP solid dimensions match its canonical millimeter bounds

    Examples:
      | unit        |
      | centimeters |
      | meters      |
      | inches      |

  Scenario Outline: Rich B-Rep STEP topology extracts faces and coaxial bores for <shape>
    Given a rich B-Rep STEP model for <shape>
    When I inspect the rich B-Rep topology for <shape>
    Then the inspected B-Rep topology satisfies the <shape> feature expectations

    Examples:
      | shape                   |
      | multi-hole-concave-plate|
      | spherical-face-solid    |
      | coaxial-stepped-bore    |

  Scenario Outline: STL 2.5D feature recognition extracts <feature>
    Given a synthesized triangle mesh STL for <feature>
    When I import the STL mesh and inspect its recognized 2.5D features
    Then STL feature recognition detects the expected <feature> surfaces

    Examples:
      | feature                  |
      | horizontal-cylindrical-bore |
      | tangent-fillet-pocket    |

  Scenario Outline: Extended CAD measurement computes <pair> distance and formatted summary
    Given a CAD measurement scene prepared for <pair>
    When I measure the extended CAD target pair <pair>
    Then the extended CAD measurement for <pair> produces a finite result and unit-formatted summary

    Examples:
      | pair           |
      | skew-cylinders |
      | face-to-axis   |
      | face-to-edge   |
      | edge-to-edge   |
      | sketch-point   |

  Scenario Outline: CAD measurement target resolution rejects single-fault <fault>
    Given a CAD measurement scene prepared for error case <fault>
    When I attempt to measure the invalid CAD target <fault>
    Then CAD measurement resolution rejects <fault> with a structured error

    Examples:
      | fault                    |
      | face-not-found           |
      | face-not-planar          |
      | face-not-cylindrical     |
      | edge-not-found           |
      | vertex-out-of-range      |
      | unresolved-sketch-target |

  Scenario Outline: Non-destructive model transform <transform> reorients or validates part bounds
    Given a CAD part model prepared for transform mode <transform>
    When I apply the non-destructive model transform <transform>
    Then the transformed CAD model matches the <transform> orientation and validation outcome

    Examples:
      | transform              |
      | lay-flat-to-neg-z      |
      | align-edge-to-x        |
      | fit-axis-length        |
      | mirror-x-axis          |
      | invalid-zero-scale     |
