@cam @boundaries
Feature: 2.5D and 3D Machining Boundaries and Cutting Areas
  As a CNC Machinist
  I want 2.5D and 3D operations to honor model silhouettes, model bounding boxes, selected regions, open boundaries, rest machining, and stock clipping
  So that toolpaths machine only the intended cutting area without corner air-cuts, gouges, or overtravel

  Scenario Outline: Model silhouette machining boundary on <operation> follows a circular part outline without corner air-cuts
    Given a circular-dome 3D model
    And a 3-axis setup with rectangular-box stock
    And a <operation> operation
    And a model-silhouette boundary with tool-inside
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the model silhouette matches the circular part outline without corner air-cuts
    And setup stock simulation reports zero critical-crashes-or-gouges

    Examples:
      | operation   |
      | 3d-parallel |
      | 3d-scallop  |

  Scenario: Selecting a region-based 3D machining boundary with no selected contours emits a fallback warning
    Given a circular-dome 3D model
    And a 3-axis setup with rectangular-box stock
    And a 3d-parallel operation
    And a selected-region boundary with no-contours
    When I generate toolpaths for the setup
    Then toolpath generation emits a empty-selected-regions-fallback CAM warning

  Scenario Outline: 3D Adaptive roughing honors <mode> containment on rectangular box stock
    Given a circular-dome 3D model
    And a 3-axis setup with rectangular-box stock
    And a 3d-adaptive operation with <mode> stock-box boundary
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then 3D Adaptive roughing honors the <mode> stock-box containment margin
    And setup stock simulation reports zero critical-crashes-or-gouges

    Examples:
      | mode            |
      | tool-inside     |
      | tool-center     |
      | tool-outside    |
      | negative-offset |

  Scenario: 3D Adaptive roughing stays within a circular cylindrical raw-stock footprint
    Given a circular-dome 3D model
    And a 3-axis setup with cylindrical stock
    And a 3d-adaptive operation with tool-outside stock-box boundary
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then 3D Adaptive roughing stays within the circular cylindrical raw stock footprint
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario Outline: Model silhouette with <toggle> controls whether 3D roughing machines interior through-hole voids
    Given a hollow-ring 3D model
    And a 3-axis setup with rectangular-box stock
    And a 3d-adaptive operation with a smaller-flat-endmill cutter
    And a model-silhouette boundary with <toggle>
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then <behavior> the central through-hole void
    And setup stock simulation reports zero critical-crashes-or-gouges

    Examples:
      | toggle                 | behavior                             |
      | filled-through-holes   | filling-through-holes-machines-inside |
      | unfilled-through-holes | keeping-through-holes-unfilled-skips  |

  Scenario: Model bounding-box boundary applies signed per-side offsets while preserving sharp corners
    Given a concave-waisted 3D model
    And a 3-axis setup with extended-rectangular-box stock
    And a facing operation
    And a model-bounding-box boundary with signed-per-side-offsets
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the model bounding-box boundary applies signed per-side offsets
    And the model bounding-box boundary preserves sharp corners
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario: Model bounding-box boundary clears concave exterior bays while stopping short of extended raw stock ends
    Given a concave-waisted 3D model
    And a 3-axis setup with extended-rectangular-box stock
    And a 3d-adaptive operation
    And a model-bounding-box boundary with tool-outside
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the 3D Adaptive roughing toolpath clears the concave exterior bays
    And the 3D Adaptive roughing toolpath stops short of the extended stock ends
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario: Collapsing a model bounding-box boundary with excessive negative offsets warns without generating invalid passes
    Given a concave-waisted 3D model
    And a 3-axis setup with rectangular-box stock
    And a 3d-adaptive operation
    And a model-bounding-box boundary with collapsed-negative-offsets
    When I attempt to generate toolpaths for the setup
    Then toolpath generation emits a collapsed-model-bounding-box CAM warning
    And toolpath generation produces no invalid cutting passes for the collapsed boundary

  Scenario Outline: 3D undercut machining restricts passes to a selected machining boundary with <mode> containment
    Given a overhanging-wall 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-undercut operation with a lollipop cutter
    And a selected-region boundary with <mode>
    When I generate toolpaths for the setup
    And I run volumetric-3d stock simulation
    Then 3D undercut passes stay strictly within the <mode> containment boundary
    And volumetric stock simulation reports zero critical-crashes-or-gouges

    Examples:
      | mode         |
      | tool-inside  |
      | tool-outside |

  Scenario: Auto-detected 3D edge deburring restricts chamfered edges to a selected machining boundary
    Given a machined-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-edge-deburring operation
    And a selected-region boundary with half-part-region
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the restricted 3D edge deburring toolpath chamfers only sharp edges inside the selected boundary
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario: Facing a non-rectangular region with a raised boss clears the flat deck while avoiding the boss and empty quadrants
    Given a l-shaped-raised-boss 3D model
    And a 3-axis setup with exact-model-box stock
    And a facing operation
    And a selected-region boundary with l-shaped-deck-around-boss
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the facing toolpath avoids the raised boss and empty quadrant with a finishing pass
    And simulated stock clears the L-shaped deck to target depth
    And simulated stock leaves the raised boss and empty quadrant untouched
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario: Closed 2D pocket stays strictly inside the pocket boundary
    Given a pure-2d setup with rectangular-box stock
    And a 2d-pocket operation
    And the operation uses closed-outer-boundary
    When I generate toolpaths for the setup
    Then the closed 2D pocket stays strictly inside the pocket boundary

  Scenario Outline: Open-boundary <operation> approaches from outside the pocket boundary
    Given a pure-2d setup with rectangular-box stock
    And a <operation> operation
    And the operation uses open-outer-boundary
    When I generate toolpaths for the setup
    Then the open-boundary 2D pocket approaches from outside the boundary

    Examples:
      | operation   |
      | 2d-pocket   |
      | 2d-adaptive |

  Scenario: Inside-out 2D Pocket with an internal island enters via helical ramp clear of the island regardless of stepover remainder
    Given a pure-2d setup with rectangular-box stock
    And a 2d-pocket operation
    And the operation uses inside-out-island-sliver
    When I generate toolpaths for the setup
    Then the enclosed pocket enters via a helical ramp inside the pocket walls
    And every cutting pass stays clear of the central island

  Scenario: 2D Adaptive rest machining finishes radial stock left around an internal circular island by an upstream rougher
    Given a pocketed-plate-with-island 3D model
    And a 3-axis setup with exact-model-box stock
    And a 2d-adaptive operation with a larger-flat-endmill cutter
    And the operation uses radial-stock-to-leave
    And a 2d-adaptive operation with a smaller-flat-endmill cutter
    And the operation uses rest-machining-from-previous
    When I generate toolpaths for the setup
    Then the rest-machined 2D Adaptive operation emits finishing arcs that remove the remaining radial stock around the circular island

  Scenario: Open-chain 2D contour extends tangentially beyond both endpoints
    Given a prismatic-block 3D model
    And a 3-axis setup with exact-model-box stock
    And a 2d-contour operation
    And the operation uses open-chain-tangential-extension
    When I generate toolpaths for the setup
    Then the open-chain 2D contour cutting pass extends tangentially beyond both original endpoints by the generated extension distance

  Scenario: 2D contour clipping to stock bounds trims oversized passes to the raw stock footprint
    Given a prismatic-block 3D model
    And a 3-axis setup with exact-model-box stock
    And a 2d-contour operation
    And the operation uses clip-to-stock-bounds
    When I generate toolpaths for the setup
    Then the clipped 2D contour cutting pass trims to the raw stock footprint without overtravel
