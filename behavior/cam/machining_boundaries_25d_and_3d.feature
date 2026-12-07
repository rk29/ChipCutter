@cam @boundaries
Feature: 2.5D and 3D Machining Boundaries and Cutting Areas
  As a CNC Machinist
  I want 2.5D and 3D operations to honor model silhouettes, model bounding boxes, selected regions, open boundaries, rest machining, and stock clipping
  So that toolpaths machine only the intended cutting area without corner air-cuts, gouges, or overtravel

  Scenario: Model silhouette machining boundary follows a circular part outline without corner air-cuts
    Given a setup with a circular dome part in rectangular stock and 3-axis finishing operations using a model silhouette machining boundary with tool inside
    When I generate toolpaths for the setup
    And I run stock simulation for the setup
    Then the model silhouette matches the circular part outline without corner air-cuts
    And stock simulation reports zero critical crashes or gouges

  Scenario: Selecting a region-based 3D machining boundary with no selected contours emits a fallback warning
    Given a setup with a circular dome part and a 3-axis finishing operation configured with a selected-region machining boundary but no selected contours
    When I generate toolpaths for the setup
    Then the generated 3-axis finishing toolpath includes a fallback warning for missing selected contours

  Scenario: 3D Adaptive roughing honors tool containment modes, negative boundary offsets, and circular cylindrical-stock footprints
    Given a setup with a circular dome part comparing box-stock containment modes, a negative boundary offset, and cylindrical raw stock for 3D Adaptive roughing
    When I generate toolpaths for the setup
    And I run stock simulation for the setup
    Then 3D Adaptive roughing honors tool inside, center, outside, and negative boundary offsets on box stock
    And 3D Adaptive roughing stays within the circular cylindrical raw stock footprint
    And stock simulation reports zero critical crashes or gouges

  Scenario: Toggling through-hole filling on a model silhouette controls whether 3D roughing machines interior through-hole voids
    Given a setup with a hollow ring part and 3D Adaptive roughing operations comparing filled versus unfilled model silhouette through-holes
    When I generate toolpaths for the setup
    And I run stock simulation for the setup
    Then filling through-holes machines inside the central through-hole void
    And keeping through-holes unfilled skips the central through-hole void
    And stock simulation reports zero critical crashes or gouges

  Scenario: Model bounding-box boundary with per-side offsets clears concave exterior bays while stopping short of extended raw stock ends
    Given a setup with a concave waisted part inside extended raw stock configured with model bounding-box facing and 3D Adaptive roughing operations
    When I generate toolpaths for the setup
    And I run stock simulation for the setup
    Then the model bounding-box boundary applies signed per-side offsets while preserving sharp corners
    And the 3D Adaptive roughing toolpath clears the concave exterior bays while stopping short of the extended stock ends
    And stock simulation reports zero critical crashes or gouges

  Scenario: Collapsing a model bounding-box boundary with excessive negative offsets warns clearly without generating invalid passes
    Given a setup with a concave waisted part and a 3D Adaptive roughing operation whose negative model bounding-box offsets collapse the machining region
    When I attempt to generate toolpaths for the setup
    Then the collapsed model bounding-box boundary emits a clear diagnostic warning
    And toolpath generation produces no invalid cutting passes for the collapsed boundary

  Scenario: 3D undercut machining restricts passes to a selected machining boundary
    Given a setup with an overhanging wall part and 3D lollipop undercut operations restricted to a selected machining boundary with tool inside and tool outside containment
    When I generate toolpaths for the setup
    And I run volumetric 3D stock simulation for the setup
    Then 3D undercut passes stay strictly within each configured containment boundary
    And volumetric stock simulation reports zero critical collisions or gouges

  Scenario: Auto-detected 3D edge deburring restricts chamfered edges to a selected machining boundary
    Given a setup with a machined plate part and auto-detected 3D edge deburring operations comparing full part coverage against a half-part selected machining boundary
    When I generate toolpaths for the setup
    And I run stock simulation for the setup
    Then the restricted 3D edge deburring toolpath chamfers only sharp edges inside the selected boundary
    And stock simulation reports zero critical crashes or gouges

  Scenario: Facing a non-rectangular region with a raised boss clears the flat deck while avoiding the boss and empty quadrants
    Given a setup with an L-shaped part featuring a raised boss and a facing operation bound to the L-shaped region around the boss
    When I generate toolpaths for the setup
    And I run stock simulation for the setup
    Then the facing toolpath avoids the raised boss and empty quadrant with a finishing pass
    And simulated stock clears the L-shaped deck to target depth while leaving the raised boss and empty quadrant untouched
    And stock simulation reports zero critical crashes or gouges

  Scenario: Treating a 2D pocket outer boundary as open approaches from outside the boundary while closed pockets stay inside
    Given a pure-2D setup with rectangular pocket operations comparing closed containment against treating the outer boundary as open
    When I generate toolpaths for the setup
    Then the closed 2D pocket stays strictly inside the pocket boundary
    And the open-boundary 2D pockets approach from outside the boundary

  Scenario: Inside-out 2D Pocket with an internal island enters via helical ramp clear of the island regardless of stepover remainder
    Given a setup with an inside-out 2D Pocket operation around a central island whose channel width leaves a narrow stepover remainder
    When I generate toolpaths for the setup
    Then the inside-out island pocket enters via a helical ramp
    And every cutting pass stays clear of the central island

  Scenario: 2D Adaptive rest machining finishes radial stock left around an internal circular island by an upstream rougher
    Given a setup with a pocketed part containing an internal circular island roughed by a larger endmill and rest-machined by a smaller 2D Adaptive endmill
    When I generate toolpaths for the setup
    Then the rest-machined 2D Adaptive operation emits finishing arcs that remove the remaining radial stock around the circular island

  Scenario: Open-chain 2D contour extends tangentially beyond both endpoints
    Given a setup with an open-chain 2D contour operation configured with a positive open-chain tangential extension
    When I generate toolpaths for the setup
    Then the open-chain 2D contour cutting pass extends tangentially beyond both original endpoints by the generated extension distance

  Scenario: 2D contour clipping to stock bounds trims oversized passes cleanly to the raw stock footprint
    Given a setup with an oversized open-chain 2D contour operation extending past raw stock with clip to stock bounds enabled
    When I generate toolpaths for the setup
    Then the clipped 2D contour cutting pass trims cleanly to the raw stock footprint without overtravel
