@cam @undercut @threading @simulation
Feature: Undercut Machining, 3D Deburring, and Thread Milling Verification
  As a CNC Machinist
  I want volumetric stock simulation to verify lollipop edge deburring, 3D undercut neck clearance, helical thread milling, and undercut pre-slot safety
  So that undercuts and threads machine cleanly without neck collisions, unsafe plunges, or missed edges

  Scenario: Lollipop 3D edge deburring machines underside overhang rims cleanly in volumetric stock simulation
    Given a setup with an overhanging flange part and an auto-detected lollipop 3D edge deburring operation with underside back-chamfering enabled
    When I generate toolpaths for the setup
    And I run volumetric 3D stock simulation on the machined part
    Then the lollipop deburring toolpath machines the underside overhang rims and removes measurable bevel material
    And volumetric stock simulation reports zero critical collisions or gouges

  Scenario: Auto-detected 3D edge deburring targets sharp upper edges while ignoring smooth fillets and vertical walls
    Given a setup with a machined plate part and an auto-detected 3D edge deburring operation configured to exclude vertical walls and smooth fillets
    When I generate toolpaths for the setup
    And I run volumetric 3D stock simulation on the machined part
    Then the auto-detected 3D deburring toolpath cuts only sharp horizontal upper edges at the configured chamfer depth
    And volumetric stock simulation reports zero critical collisions or gouges

  Scenario: 3D lollipop undercut machining clips passes to preserve neck clearance beneath overhanging lips and enters in open air
    Given a setup with a sloped overhanging underside wall and a 3D lollipop undercut operation configured with positive neck clearance
    When I generate toolpaths for the setup
    And I run volumetric 3D stock simulation for the setup
    Then the 3D lollipop undercut passes preserve neck clearance beneath the overhanging lip and enter and exit in open air
    And volumetric stock simulation carves the undercut cavity while preserving the overhanging roof
    And volumetric stock simulation reports zero critical collisions or gouges

  Scenario: Simulating a pre-drilled pilot hole followed by helical thread milling succeeds with zero gouge or reach diagnostics
    Given a setup with a machined plate part containing a cylindrical bore drilled to pilot size and followed by internal helical thread milling
    When I generate toolpaths for the setup
    And I run volumetric 3D stock simulation for the setup
    Then volumetric stock simulation reports zero critical collisions or gouges
    And volumetric stock simulation reports zero flute-reach diagnostics for the thread milling operation

  Scenario: Simulating a thread mill plunging into solid stock or exceeding neck reach reports critical diagnostics
    Given a setup with solid raw stock testing an un-drilled thread mill plunge and an over-depth thread mill exceeding cutter neck reach
    When I configure an un-drilled helical thread milling plunge into solid stock
    And I run volumetric 3D stock simulation for the setup
    And I configure an over-depth helical thread milling pass exceeding cutter neck reach
    And I run volumetric 3D stock simulation for the setup
    Then plunging a thread mill into solid stock reports a critical unsafe plunge diagnostic
    And stock simulation reports a flute-reach diagnostic

  Scenario: Simulating an undercut slot or dovetail without a pre-slotted entry throat flags a critical neck collision
    Given a setup with raw stock containing T-slot and dovetail undercut operations without a preceding entry throat pre-slot
    When I generate toolpaths for the setup
    And I run volumetric 3D stock simulation for the setup
    Then volumetric stock simulation flags critical neck-reach collisions on both the T-slot and dovetail undercut operations
